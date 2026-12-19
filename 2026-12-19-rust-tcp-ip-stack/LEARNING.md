# Learning: a TCP/IP stack in user space, in Rust

**Source:** "Let's Code a TCP/IP Stack" by Sami Niiranen (saminiir.com), five parts, listed under C/C++ in
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning):

1. Ethernet & ARP
2. IPv4 & ICMPv4
3. TCP Basics & Handshake
4. TCP Data Flow & Socket API
5. TCP Retransmission

The tutorial's site can't be reached from the build environment, so this follows the series' plan from
the RFCs rather than from its text. The plan: open a Linux **TAP device**, a fake network card whose
other end is a file descriptor, and write everything above the wire yourself until the kernel's own
`ping`, `curl` and `nc` can talk to it. The series is in C. This is Rust, since C, and every other
language used in the last 7 entries, is excluded by the repo's rotation rule. Nothing was copied from the
tutorial.

> Written by the daily-project routine (Claude), not by the repo owner.

| Tutorial | Here | Why |
|---|---|---|
| C, `ip` commands to set up the TAP | Rust, no dependencies; the TAP and its host-side address are set up with `ioctl`s declared by hand (`src/tap.rs`) | the `ip` tool isn't installed here, and seeing `struct ifreq` byte by byte was the point |
| A thread for TAP reads and one for timers, with locks | one loop. The stack does no I/O: frames in, frames out, the time passed as an argument | the same code runs on a fake clock in tests and on the real TAP |
| Socket API over IPC, so ordinary programs can use it (`LD_PRELOAD`) | a non-blocking `listen/accept/connect/send/recv/close` on the `Stack` | the IPC shim is a lot of plumbing that teaches little about TCP |
| Retransmission (part 5) | RFC 6298 RTO with Karn's rule and backoff, plus fast retransmit, NewReno partial ACKs, a persist timer and a FIN-WAIT-2 timeout | each one turned out to be needed, see below |

## Run it

Needs root (or `CAP_NET_ADMIN`) and `/dev/net/tun`.

```sh
cargo test                         # 57 tests; the 8 Linux ones print SKIP without TAP access
sudo cargo run --bin tcpipd        # tap0: host 10.0.0.1, our stack 10.0.0.2

ping 10.0.0.2                      # ICMP echo
curl http://10.0.0.2/              # a tiny HTTP server: a page of the stack's counters
nc 10.0.0.2 7                      # RFC 862 echo
```

`tcpipd [ifname] [host-ip] [stack-ip]` changes the defaults. The host end of the TAP gets `host-ip`/24.
Our stack is a *different machine* on that subnet with its own MAC (`02:00:5e:00:00:02`), so the kernel
ARPs for it, routes to it and runs real TCP against it.

## Layout

```
src/checksum.rs   RFC 1071 Internet checksum, the TCP pseudo-header
src/ether.rs      Ethernet II frames
src/arp.rs        ARP packets (RFC 826)
src/ipv4.rs       IPv4 header: validate, cut at total length, refuse fragments; build with DF
src/icmp.rs       echo request/reply
src/tcp.rs        TCP segment parse/build, options (MSS), wrapping sequence comparisons
src/tcb.rs        one connection: the state machine, send/receive buffers, timers (~900 lines, the heart)
src/stack.rs      demux, ARP cache + queue of packets waiting on ARP, connection table, socket API
src/tap.rs        TAP device, host-side ioctls, poll(2), the driver loop (with optional frame loss)
src/apps.rs       echo and HTTP servers on the socket API
src/bin/tcpipd.rs the daemon
tests/tcb.rs      two TCBs wired back to back, no IP, a hand-moved clock
tests/sim.rs      two whole stacks on a simulated Ethernet: latency, loss, reordering, duplication
tests/linux.rs    our stack on a real TAP with the Linux kernel on the other side
```

## What I learned

### 1. Keep the protocol free of I/O, and the testing gets easy

`Stack::receive(frame, now)`, `Stack::poll(now)` and `Stack::pop_frame()` are the whole interface to the
outside world. The stack never reads the clock or touches a file descriptor. That made it possible to
test the same code three ways:

- **TCB level** (`tests/tcb.rs`): hand one connection's segments to another and step time by hand. This
  is where RFC rules get tested exactly, such as "this RST gets a challenge ACK" or "this ACK must not
  update the RTT".
- **Two stacks on a simulated wire** (`tests/sim.rs`): 5 ms latency and a seeded random generator for
  loss, reordering and duplication. The clock is fake, so a test that waits out 243 s of
  retransmission backoff finishes in milliseconds, and a failing seed replays exactly.
- **Against Linux** (`tests/linux.rs`): a real TAP, with `std::net::TcpStream` on the host side. Linux
  is the reference implementation. If it accepts our segments and its data reaches us intact, we got
  the wire format and the state machine right.

The first two would catch nothing if I'd misread an RFC the same way on both ends. The third would.

### 2. TAP: the host is the other computer

`open("/dev/net/tun")` plus `ioctl(TUNSETIFF, IFF_TAP | IFF_NO_PI)` creates an interface. Each `read()`
returns one Ethernet frame the kernel sent, and each `write()` injects one. (Without `IFF_NO_PI` every
frame comes with a 4-byte prefix.) Giving the host end an address is what `ip addr add` does:
`SIOCSIFADDR` and `SIOCSIFNETMASK` with a `struct sockaddr_in` packed into the 24-byte union of
`struct ifreq`, then `SIOCGIFFLAGS`/`SIOCSIFFLAGS` to set `IFF_UP`. Writing those structs by hand is
fiddly. The address family is in host byte order and the address in network order, inside the same
struct.

The first thing Linux sends on a new interface is IPv6 router solicitations and MLD reports, so the
stack drops non-IPv4 EtherTypes, and the driver turns IPv6 off on the interface.

### 3. Checksums: one bug in my test, one in the IP layer that a test caught

The Internet checksum is a one's-complement sum, so **it's commutative**. I wrote a test asserting that
a segment parsed with source and destination swapped fails the checksum. It doesn't fail. The
pseudo-header sums the same two addresses in the other order. The test now checks with a *different*
address, and keeps a comment about the swap.

Minimum-size Ethernet frames are padded to 60 bytes. A SYN is 54 bytes on the wire, so it arrives
with 6 bytes of zeros after it. `ipv4::parse` must cut the payload at the IP header's *total length*,
not at the end of the frame. Otherwise those zeros become TCP payload and the TCP checksum fails.
Breaking that deliberately is caught by `round_trip_and_padding_is_cut`.

### 4. Sequence numbers live on a circle

`a < b` for sequence numbers means `(a.wrapping_sub(b) as i32) < 0`: b is less than 2³¹ ahead.
`transfer_across_sequence_number_wraparound` starts both connections a few hundred bytes below 2³² and
moves 20 KB each way. Replacing the comparison with plain `<` is caught.

To keep the wraparound out of the out-of-order buffer, segments that arrive early are keyed by **stream
offset** (a `u64` that counts bytes delivered so far), not by sequence number. A `BTreeMap` then
gives them back in order with no special cases.

### 5. `snd_nxt` isn't the highest byte sent. Keep `snd_max`

On a retransmission timeout the stack does go-back-N: `snd_nxt = snd_una`, then resends from there.
But the receiver may already hold most of what was in flight. Then the ACK for the resent segment jumps
far *past* the new `snd_nxt`. RFC 9293's rule says "an ACK for something not yet sent: drop it". Applied
to `snd_nxt`, that rule drops exactly the ACK that would end recovery. The connection then times out
again and again. The fix is to track `snd_max`, the highest sequence number ever sent, and accept ACKs up
to that. Four tests catch the mutation that compares against `snd_nxt`.

### 6. The first simulation test found a real bug: `close()` during the handshake

The test harness writes its data and calls `close()` straight away, before the SYN has been answered.
My `close()` in SYN-SENT simply deleted the connection, as the RFC says when there's nothing to send. But
there *was* something to send. RFC 9293 3.10.4 says to queue the FIN until the connection is established.
Now `close()` in SYN-SENT or SYN-RECEIVED sets `fin_queued`, and on establishment the state goes
straight to FIN-WAIT-1.

### 7. RFC 5961: don't let a guessed RST kill a connection

The original TCP accepted any RST whose sequence number fell anywhere in the receive window. With a 64 KB
window, an off-path attacker has to guess one of only 65,536 windows across the 2³² sequence space.
RFC 5961 says:

- A RST is believed only if `seq == rcv_nxt` exactly.
- Any other in-window RST gets a **challenge ACK**. The real peer answers that with an exact RST. An
  attacker doesn't see it.
- A SYN on an open connection also gets a challenge ACK, not a reset.

`blind_rst_gets_a_challenge_ack_exact_rst_resets` checks all three, and catches the "any in-window
RST resets" breakage.

### 8. The retransmission timer, by the numbers

RFC 6298, as tested in `rto_follows_rfc6298`. The first RTT sample R gives SRTT = R and
RTTVAR = R/2, so RTO = SRTT + 4·RTTVAR, which is 300 ms for R = 100 ms. Each later sample updates
RTTVAR = ¾·RTTVAR + ¼·|SRTT − R|, then SRTT = ⅞·SRTT + ⅛·R. A second sample of 20 ms gives exactly
320 ms.

- **Karn's rule:** never time a segment that was retransmitted, because its ACK might be for either
  copy. A test acknowledges a retransmission 5 s late and checks the RTO doesn't move.
- **Backoff:** double the RTO on each timeout, up to a cap. I expected an unanswered SYN to give up
  after 1+2+…+256 = 511 s and wrote the test that way. It took 243 s. The cap is 60 s, so the sum is
  1+2+4+8+16+32+60+60+60. The test was wrong, not the code.
- **Minimum RTO:** the RFC says 1 s. Linux uses 200 ms, and so does this stack. On a TAP the RTT is
  microseconds.

### 9. Fast retransmit, NewReno, and why a 1-in-7 loss rate is still slow

Three duplicate ACKs mean a segment was lost but later ones arrived. Resend it now, don't wait for the
timer. Then, if a *second* segment in the same window was also lost, the ACK for the resend stops at the
second hole. That's a **partial ACK**, and NewReno (RFC 6582) resends the second hole immediately.
`newreno_partial_ack_resends_the_second_hole_without_a_timeout` loses segments 0 and 4 of 8, and the
transfer finishes with zero timeouts.

Against Linux, with every 7th IP frame dropped in each direction, a 400 KB echo still needs about **45
timeouts** and 10–15 s. I measured to find out why:

- Fast retransmit almost never fires in the echo test because **both directions carry data**. Linux's
  ACKs ride on its own data segments, and RFC 5681 counts an ACK as a duplicate only if it carries no
  data and doesn't change the window. As an experiment, counting data-carrying ACKs too took the
  timeouts from about 45 to about 30, and fast retransmits from about 20 to about 35. I reverted it,
  because the RFC rule exists to avoid false retransmits.
- A one-way upload (`lossy_upload_to_linux`, where Linux's ACKs are pure) still needs about 30 timeouts
  for about 300 segments. At a 14% loss rate the congestion window rarely grows past a few segments,
  and three duplicate ACKs need at least four segments in flight.

Real Linux copes much better because of SACK (it says exactly which blocks arrived), RACK-TLP
(time-based loss detection and a tail-loss probe), and Limited Transmit. None of those are here. The
numbers are the honest cost.

### 10. Flow control: zero windows and the persist timer

If the receiving application stops reading, its window drops to zero and the sender must stop. The
receiver then has nothing to say until the application reads again, and the window update it sends then
can be lost. So the sender runs a **persist timer** and every so often pushes one byte past the closed
window. The ACK that byte provokes carries the current window.

`zero_window_then_reopen_via_persist_probes` stalls a reader for 20 simulated seconds. The sender sends
between 3 and 12 probes (the test's bounds), each further apart than the last, the connection stays alive (a reply to a probe resets the retry counter), and the
remaining 135 KB arrives intact once reading resumes. Turning off the probes is caught.

The receiving side avoids silly window syndrome. After a read, a window update is sent only once the
window has grown by a full segment or half the buffer.

### 11. FIN-WAIT-2 needs a timeout, which a hanging test revealed

To check counters after a test, I made the harness wait until the stack held no sockets. The HTTP test
then hung forever. The client's `TcpStream` was still alive, so Linux never sent its FIN, and our side
sat in FIN-WAIT-2. RFC 9293 sets no time limit there, so a peer that never closes leaks the connection
forever. Linux applies `tcp_fin_timeout` (60 s), and this stack now does the same.
`fin_wait_2_times_out_when_the_peer_never_closes` covers it.

Chasing that hang turned up a second problem, in the test harness. A leftover test process still held
the TAP interfaces, so `Tap::open` failed with `EBUSY`, and my tests treated *any* open error as "TAP
not available, SKIP". The test passed without running. Now only `ENOENT`/`EPERM` count as a skip, and
anything else fails.

### 12. ARP: learn from what is addressed to you

RFC 826's merge rule: when an ARP packet arrives, *refresh* the sender's entry if you already have one,
but *add* a new entry only if the packet is for you. Otherwise every host's cache would fill with every
conversation on the LAN. My first test suite passed whether or not that rule was there, so it was a
surviving mutation. `arp_only_learns_from_packets_aimed_at_us` now covers it.

Packets that need an address still being resolved wait in a per-host queue (32 packets, 3 ARP requests 1
s apart) and go out as soon as the reply arrives. One shortcut is safe on a LAN: when an IPv4 packet
arrives from a neighbour, the stack learns that neighbour's MAC from the frame. That's why answering a
`ping` doesn't need an ARP round trip.

## Tests

57 tests: 19 unit, 17 TCB, 13 simulation, 8 against Linux.

- **Against Linux:** ping (5 replies), a 1 MiB echo (about 9 ms in the test profile, zero timeouts), RST
  for a closed port (`ConnectionRefused`), an active open from our stack to a Linux listener with a 300 KB
  upload and a reply, a 400 KB echo with every 7th frame dropped both ways, a 300 KB upload under the
  same loss, 24 concurrent clients, and HTTP. After the fixes in section 11, the full suite ran 8
  times in a row with 57/57 each time.
- **Simulation:** 1 MB / 700 KB both ways on a clean link; 6 seeds of 5% loss + 3% duplication + 10%
  reordering, asserting that retransmission, out-of-order buffering and duplicate rejection all actually
  happened; 20% loss; a refused connect; SYN timeout after exactly 243 s; a peer vanishing mid-transfer;
  zero window with persist probes; the backlog limit (8 of 12 connections get in, the other 4 get in by
  retransmitting their SYN once the app accepts); FIN-WAIT-2 timeout; ARP merge rule; ICMP; frames for
  other hosts dropped.

### Deliberate breakages

Each line below is a one-line change to the code, followed by a full `cargo test`.

| Breakage | Caught by |
|---|---|
| checksum ignores an odd trailing byte | checksum and ICMP unit tests, 4 Linux tests |
| IP payload not cut at total length | `round_trip_and_padding_is_cut` |
| sequence `lt` without wraparound | `sequence_comparisons_wrap`, the wraparound transfer |
| any in-window RST resets (no RFC 5961) | `blind_rst_gets_a_challenge_ack_exact_rst_resets` |
| Karn's rule off | Karn test, both lossy Linux tests |
| out-of-order segments discarded | fast-retransmit test, NewReno test, lossy Linux echo |
| ACKs checked against `snd_nxt` instead of `snd_max` | 5 tests (sim loss, zero window, both lossy Linux tests) |
| FIN accepted out of order | lossy sim, lossy Linux echo |
| go-back-N forgets to resend FIN | lossy sim, both lossy Linux tests |
| no RTO backoff | SYN-timeout test, Karn test, lossy Linux echo |
| window update ignores SND.WL1/WL2 ordering | `a_reordered_older_ack_cannot_shrink_the_send_window` ¹ |
| persist timer never probes | zero-window test |
| `close()` in SYN-SENT drops queued data | 3 sim tests |
| no receive-window trimming | `data_beyond_the_receive_window_is_trimmed` ¹, lossy Linux echo |
| ARP queue not flushed on reply | handshake and backlog sim tests, Linux active open |
| no RST for a closed port | sim and Linux "refused" tests |
| backlog not enforced | backlog test |
| ARP learns from every packet | `arp_only_learns_from_packets_aimed_at_us` ¹ |
| no FIN-WAIT-2 timeout | FIN-WAIT-2 test |
| NewReno partial ACK ignored | NewReno test, lossy sim |

All 20 are caught. ¹ These three survived the first run, and the tests named here were written because
of that.

## Not done

- **No IP fragment reassembly.** Fragments are dropped. TCP never needs them here: we send DF and
  segments of at most the MSS, and we announce MSS 1460.
- **No window scaling, SACK or timestamps.** Since we don't offer them in our SYN, Linux doesn't use
  them. The window is at most 64 KB, which is fine on a LAN, though not on a long fat pipe.
- **No delayed ACKs, no Nagle.** Every data segment is ACKed immediately. That's simpler and more
  chatty.
- **No UDP, no ICMP errors** (port unreachable, fragmentation needed), no IPv6. The ARP cache never
  expires entries.
- **Initial sequence numbers** follow RFC 6528's shape: a 4 µs clock plus a keyed hash of the
  four-tuple. The hash is std's `RandomState` (SipHash, randomly keyed per process), not a
  cryptographic PRF.
