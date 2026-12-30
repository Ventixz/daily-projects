//! Reed-Solomon over GF(256), the way QR codes use it (polynomial 0x11D, first root 1).

struct Tables {
    exp: [u8; 512],
    log: [u8; 256],
}

const fn build() -> Tables {
    let mut t = Tables { exp: [0; 512], log: [0; 256] };
    let mut x = 1u32;
    let mut i = 0;
    while i < 255 {
        t.exp[i] = x as u8;
        t.exp[i + 255] = x as u8;
        t.log[x as usize] = i as u8;
        x <<= 1;
        if x & 0x100 != 0 {
            x ^= 0x11D;
        }
        i += 1;
    }
    t
}

static T: Tables = build();

fn mul(a: u8, b: u8) -> u8 {
    if a == 0 || b == 0 {
        return 0;
    }
    T.exp[T.log[a as usize] as usize + T.log[b as usize] as usize]
}

/// `b` must not be 0.
fn div(a: u8, b: u8) -> u8 {
    if a == 0 {
        return 0;
    }
    T.exp[T.log[a as usize] as usize + 255 - T.log[b as usize] as usize]
}

fn pow(n: usize) -> u8 {
    T.exp[n % 255]
}

/// Polynomials here are lowest power first.
fn eval(poly: &[u8], x: u8) -> u8 {
    poly.iter().rev().fold(0, |acc, &c| mul(acc, x) ^ c)
}

/// The check bytes for `data`.
pub fn checks(data: &[u8], count: usize) -> Vec<u8> {
    // Generator: product of (x - 2^i), highest power first without the leading 1.
    let mut gen = vec![0u8; count];
    gen[count - 1] = 1;
    for i in 0..count {
        for j in 0..count {
            gen[j] = mul(gen[j], pow(i));
            if j + 1 < count {
                gen[j] ^= gen[j + 1];
            }
        }
    }
    let mut rest = vec![0u8; count];
    for &d in data {
        let factor = d ^ rest[0];
        rest.rotate_left(1);
        rest[count - 1] = 0;
        for (r, &g) in rest.iter_mut().zip(&gen) {
            *r ^= mul(g, factor);
        }
    }
    rest
}

/// How many wrong bytes a block may have. The two shortest codes hold some of their strength back:
/// repairing more would too often "repair" garbage into a wrong text.
pub fn max_errors(checks: usize) -> usize {
    match checks {
        7 => 2,
        10 => 4,
        n => n / 2,
    }
}

fn syndromes(block: &[u8], checks: usize) -> Vec<u8> {
    (0..checks).map(|i| block.iter().fold(0, |acc, &c| mul(acc, pow(i)) ^ c)).collect()
}

/// Repairs `block` (data, then check bytes) in place. Returns the number of bytes changed, or None
/// if it is beyond repair; the block is then unchanged.
pub fn repair(block: &mut [u8], checks: usize) -> Option<usize> {
    let syn = syndromes(block, checks);
    if syn.iter().all(|&s| s == 0) {
        return Some(0);
    }

    // Berlekamp-Massey: the shortest recurrence that produces the syndromes. Its coefficients are
    // the polynomial whose roots tell where the errors are.
    let mut sigma = vec![1u8];
    let mut before = vec![1u8];
    let (mut errors, mut gap, mut last) = (0usize, 1usize, 1u8);
    for n in 0..checks {
        let mut off = syn[n];
        for i in 1..=errors.min(sigma.len() - 1) {
            off ^= mul(sigma[i], syn[n - i]);
        }
        if off == 0 {
            gap += 1;
            continue;
        }
        let old = sigma.clone();
        let factor = div(off, last);
        sigma.resize(sigma.len().max(before.len() + gap), 0);
        for (i, &b) in before.iter().enumerate() {
            sigma[i + gap] ^= mul(factor, b);
        }
        if 2 * errors <= n {
            errors = n + 1 - errors;
            before = old;
            last = off;
            gap = 1;
        } else {
            gap += 1;
        }
    }
    if errors > max_errors(checks) {
        return None;
    }

    // Omega = syndromes * sigma, cut off at x^checks. Needed for the size of each error.
    let omega: Vec<u8> = (0..checks)
        .map(|n| (0..=n.min(sigma.len() - 1)).fold(0, |acc, i| acc ^ mul(sigma[i], syn[n - i])))
        .collect();

    let mut fixed = block.to_vec();
    let mut found = 0;
    for power in 0..block.len() {
        let inverse = pow(255 - power % 255);
        if eval(&sigma, inverse) != 0 {
            continue;
        }
        // The derivative keeps only odd powers, because 2 = 0 in this field.
        let slope = (1..sigma.len())
            .step_by(2)
            .fold(0, |acc, i| acc ^ mul(sigma[i], T.exp[(T.log[inverse as usize] as usize * (i - 1)) % 255]));
        if slope == 0 {
            return None;
        }
        let size = mul(pow(power), div(eval(&omega, inverse), slope));
        fixed[block.len() - 1 - power] ^= size;
        found += 1;
    }
    if syndromes(&fixed, checks).iter().any(|&s| s != 0) {
        return None;
    }
    block.copy_from_slice(&fixed);
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_bytes_match_the_worked_example_in_the_standard() {
        // ISO/IEC 18004, annex I: "01234567" as version 1-M.
        let data = [16, 32, 12, 86, 97, 128, 236, 17, 236, 17, 236, 17, 236, 17, 236, 17];
        assert_eq!(checks(&data, 10), [165, 36, 212, 193, 237, 54, 199, 135, 44, 85]);
    }

    #[test]
    fn the_shortest_codes_repair_less_than_they_could() {
        assert_eq!([7, 10, 13, 30].map(max_errors), [2, 4, 6, 15]);
    }

    #[test]
    fn repairs_up_to_the_limit_and_never_lies_just_beyond_it() {
        let mut rng = 12345u32;
        let mut next = |n: usize| {
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            rng as usize % n
        };
        for count in [7, 10, 13, 16, 17, 22, 28, 30] {
            let mut wrong = 0;
            for round in 0..400 {
                let len = 9 + next(110);
                let data: Vec<u8> = (0..len).map(|_| next(256) as u8).collect();
                let mut good = data.clone();
                good.extend(checks(&data, count));
                let limit = max_errors(count);
                let errors = if round % 2 == 0 { next(limit + 1) } else { limit + 1 };
                let mut bad = good.clone();
                let mut places: Vec<usize> = vec![];
                while places.len() < errors {
                    let at = next(good.len());
                    if !places.contains(&at) {
                        places.push(at);
                        bad[at] ^= 1 + next(255) as u8;
                    }
                }
                let before = bad.clone();
                let result = repair(&mut bad, count);
                if errors <= limit {
                    assert_eq!(result, Some(errors));
                    assert_eq!(bad, good);
                } else if result.is_none() {
                    assert_eq!(bad, before, "a failed repair must leave the block alone");
                } else {
                    wrong += 1;
                }
            }
            assert!(wrong <= 4, "{count} check bytes: {wrong} of 200 hopeless blocks were 'repaired'");
        }
    }
}
