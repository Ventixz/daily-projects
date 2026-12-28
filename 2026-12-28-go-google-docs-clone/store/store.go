// Package store keeps documents: the order of their edits, the log on disk,
// and who is listening.
package store

import (
	"bufio"
	"bytes"
	"crypto/rand"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"

	"docs/ot"
)

// MaxLen is the longest document, in characters.
const MaxLen = 200_000

var (
	ErrNotFound = errors.New("no such document")
	ErrRev      = errors.New("no such revision")
	ErrSeq      = errors.New("edits arrived out of order")
	ErrTooLong  = errors.New("the document would be too long")
	ErrInvalid  = errors.New("invalid edit")
	ErrBroken   = errors.New("this document can't be saved right now")
)

// Entry is one accepted edit. The log file is one of these per line.
type Entry struct {
	Client string `json:"c"` // public id of the author's browser tab
	Seq    int    `json:"n"` // counts that tab's edits from 1
	Time   int64  `json:"t"` // Unix milliseconds
	Op     ot.Op  `json:"o"`
}

type Caret struct {
	Client string `json:"client"`
	Name   string `json:"name"`
	Anchor int    `json:"anchor"`
	Head   int    `json:"head"`
	Gone   bool   `json:"gone,omitempty"`
}

// Event is what a listener receives: an edit, or somebody's caret.
type Event struct {
	Rev   int // the document's revision after this event
	Entry *Entry
	Caret *Caret
}

type Listener struct {
	C      chan Event // closed if the listener falls too far behind
	client string
}

type Doc struct {
	mu        sync.Mutex
	file      *os.File
	size      int64 // bytes of the log known to be good
	broken    bool
	content   ot.Op
	log       []Entry // log[i] takes revision i to i+1
	lastSeq   map[string]int
	listeners map[*Listener]bool
	carets    map[string]Caret
}

// ---------------------------------------------------------------- the store

// Store is a directory of documents. Whoever knows a document's id can edit
// it; whoever knows its view id can only read it. A view id is a hash of the
// edit id, so it can't be turned back into one.
type Store struct {
	dir  string
	mu   sync.Mutex
	docs map[string]*Doc
	view map[string]string // view id → edit id
}

func ViewID(id string) string {
	h := sha256.Sum256([]byte("view:" + id))
	return "v" + hex.EncodeToString(h[:16])
}

// PublicID is how others see a client. The secret itself must stay private:
// with it, somebody could use up the client's sequence numbers, and the real
// client's edits would be taken for repeats and dropped.
func PublicID(secret string) string {
	h := sha256.Sum256([]byte("client:" + secret))
	return hex.EncodeToString(h[:8])
}

func Open(dir string) (*Store, error) {
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return nil, err
	}
	s := &Store{dir: dir, docs: map[string]*Doc{}, view: map[string]string{}}
	files, err := os.ReadDir(dir)
	if err != nil {
		return nil, err
	}
	for _, f := range files {
		if id, ok := strings.CutSuffix(f.Name(), ".log"); ok {
			s.view[ViewID(id)] = id
		}
	}
	return s, nil
}

func (s *Store) path(id string) string { return filepath.Join(s.dir, id+".log") }

func (s *Store) Create() (string, error) {
	b := make([]byte, 16)
	rand.Read(b)
	id := "e" + hex.EncodeToString(b)
	f, err := os.OpenFile(s.path(id), os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0o600)
	if err != nil {
		return "", err
	}
	if err := f.Close(); err != nil {
		return "", err
	}
	if d, err := os.Open(s.dir); err == nil { // make the new name durable too
		d.Sync()
		d.Close()
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	s.view[ViewID(id)] = id
	return id, nil
}

// Get finds a document by either of its ids.
func (s *Store) Get(id string) (d *Doc, canEdit bool, err error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	edit, viewing := s.view[id]
	if !viewing {
		// Only ids that exist are ever used as a file name.
		if known, ok := s.view[ViewID(id)]; !ok || known != id {
			return nil, false, ErrNotFound
		}
		edit = id
	}
	if d = s.docs[edit]; d == nil {
		if d, err = load(s.path(edit)); err != nil {
			return nil, false, err
		}
		s.docs[edit] = d
	}
	return d, !viewing, nil
}

// load replays a log. A crash can leave half a line at the end, which was
// never acknowledged to anyone and is cut off. Damage anywhere else is an
// error: guessing would silently change what people wrote.
func load(path string) (*Doc, error) {
	f, err := os.OpenFile(path, os.O_RDWR, 0)
	if err != nil {
		return nil, err
	}
	d := &Doc{
		file: f, content: ot.Empty(), lastSeq: map[string]int{},
		listeners: map[*Listener]bool{}, carets: map[string]Caret{},
	}
	r := bufio.NewReader(f)
	for {
		line, err := r.ReadBytes('\n')
		if err == io.EOF {
			break // whatever is in line has no newline: torn
		}
		if err != nil {
			f.Close()
			return nil, err
		}
		var e Entry
		if err = json.Unmarshal(bytes.TrimSpace(line), &e); err == nil {
			d.content, err = ot.Compose(d.content, e.Op)
		}
		if err != nil {
			f.Close()
			return nil, fmt.Errorf("%s: line %d is damaged: %w", filepath.Base(path), len(d.log)+1, err)
		}
		d.log = append(d.log, e)
		d.lastSeq[e.Client] = e.Seq
		d.size += int64(len(line))
	}
	if err := d.rewind(); err != nil {
		f.Close()
		return nil, err
	}
	return d, nil
}

// rewind cuts the file back to the last good line.
func (d *Doc) rewind() error {
	if err := d.file.Truncate(d.size); err != nil {
		return err
	}
	_, err := d.file.Seek(d.size, io.SeekStart)
	return err
}

// ------------------------------------------------------------- one document

func (d *Doc) Snapshot() (rev int, content ot.Op) {
	d.mu.Lock()
	defer d.mu.Unlock()
	return len(d.log), d.content
}

// At rebuilds the document as it was at a revision, and says when that was.
func (d *Doc) At(rev int) (ot.Op, int64, error) {
	d.mu.Lock()
	log := d.log // entries never change, so the prefix can be read unlocked
	d.mu.Unlock()
	if rev < 0 || rev > len(log) {
		return nil, 0, ErrRev
	}
	content, when := ot.Empty(), int64(0)
	var err error
	for _, e := range log[:rev] {
		if content, err = ot.Compose(content, e.Op); err != nil {
			return nil, 0, err
		}
		when = e.Time
	}
	return content, when, nil
}

// Submit adds an edit that its author made against revision rev. Edits that
// were accepted since then are worked into it first.
//
// It is safe to repeat: a client that never heard back sends the same seq
// again, and a seq that is already in the log is not applied twice.
func (d *Doc) Submit(client string, seq, rev int, op ot.Op) error {
	if err := op.Validate(MaxLen); err != nil {
		return fmt.Errorf("%w: %w", ErrInvalid, err)
	}
	op = ot.New(op...) // the log holds canonical ops only
	d.mu.Lock()
	defer d.mu.Unlock()
	last := d.lastSeq[client]
	switch {
	case seq >= 1 && seq <= last:
		return nil
	case seq != last+1:
		return ErrSeq
	case rev < 0 || rev > len(d.log):
		return ErrRev
	}
	for _, e := range d.log[rev:] {
		var err error
		if _, op, err = ot.Transform(e.Op, op); err != nil {
			return fmt.Errorf("%w: %w", ErrInvalid, err)
		}
	}
	next, err := ot.Compose(d.content, op)
	if err != nil {
		return fmt.Errorf("%w: %w", ErrInvalid, err)
	}
	if !next.HeadingsOnNewlines() {
		return fmt.Errorf("%w: a heading level belongs on a newline", ErrInvalid)
	}
	if n := next.After(); n > MaxLen && n > d.content.After() {
		return ErrTooLong
	}
	e := Entry{Client: client, Seq: seq, Time: time.Now().UnixMilli(), Op: op}
	if err := d.append(e); err != nil {
		return err
	}
	// Only now, with the edit on disk, does anyone get to see it.
	d.log = append(d.log, e)
	d.content = next
	d.lastSeq[client] = seq
	for id, c := range d.carets {
		c.Anchor = op.Move(c.Anchor, id == client)
		c.Head = op.Move(c.Head, id == client)
		d.carets[id] = c
	}
	d.publish(Event{Rev: len(d.log), Entry: &e})
	return nil
}

func (d *Doc) append(e Entry) error {
	if d.broken {
		return ErrBroken
	}
	line, err := json.Marshal(e)
	if err != nil {
		return err
	}
	line = append(line, '\n')
	if _, err = d.file.Write(line); err == nil {
		err = d.file.Sync()
	}
	if err != nil {
		// The line may be partly there. If it can't be removed, stop writing,
		// or the next edit would be glued onto it.
		if d.rewind() != nil {
			d.broken = true
		}
		return fmt.Errorf("%w: %w", ErrBroken, err)
	}
	d.size += int64(len(line))
	return nil
}

// SetCaret records where a client's caret is and tells the others. rev is the
// revision the positions refer to.
func (d *Doc) SetCaret(client, name string, rev, anchor, head int) error {
	d.mu.Lock()
	defer d.mu.Unlock()
	if rev < 0 || rev > len(d.log) {
		return ErrRev
	}
	present := false
	for l := range d.listeners {
		present = present || l.client == client
	}
	if !present {
		return nil // nobody would ever clear it away
	}
	for _, e := range d.log[rev:] {
		own := e.Client == client
		anchor, head = e.Op.Move(anchor, own), e.Op.Move(head, own)
	}
	end := d.content.After() - 1 // the last place a caret can be
	c := Caret{Client: client, Name: name, Anchor: min(max(anchor, 0), end), Head: min(max(head, 0), end)}
	d.carets[client] = c
	d.publish(Event{Rev: len(d.log), Caret: &c})
	return nil
}

// Listen starts a subscription at revision rev. It returns the edits since
// then; everything later arrives on the channel, with nothing lost or repeated
// in between because both happen under the document's lock.
func (d *Doc) Listen(client string, rev int) (*Listener, []Entry, []Caret, error) {
	d.mu.Lock()
	defer d.mu.Unlock()
	if rev < 0 || rev > len(d.log) {
		return nil, nil, nil, ErrRev
	}
	l := &Listener{C: make(chan Event, 256), client: client}
	d.listeners[l] = true
	var carets []Caret
	for _, c := range d.carets {
		carets = append(carets, c)
	}
	return l, d.log[rev:], carets, nil
}

func (d *Doc) Leave(l *Listener) {
	d.mu.Lock()
	defer d.mu.Unlock()
	if d.listeners[l] {
		d.drop(l)
	}
}

func (d *Doc) drop(l *Listener) {
	delete(d.listeners, l)
	close(l.C)
	for other := range d.listeners {
		if other.client == l.client {
			return // reconnected before the old connection was noticed dead
		}
	}
	if c, ok := d.carets[l.client]; ok {
		delete(d.carets, l.client)
		c.Gone = true
		d.publish(Event{Rev: len(d.log), Caret: &c})
	}
}

// publish never waits. A listener with a full queue is cut off; it reconnects
// and catches up from the log, which costs no memory here.
func (d *Doc) publish(e Event) {
	var slow []*Listener
	for l := range d.listeners {
		select {
		case l.C <- e:
		default:
			slow = append(slow, l)
		}
	}
	for _, l := range slow {
		if d.listeners[l] { // dropping one can publish, and so drop another
			d.drop(l)
		}
	}
}
