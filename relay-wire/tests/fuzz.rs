//! Decoding never panics, whatever it is given: random bytes, every
//! truncation, and valid messages with bytes flipped.
mod common;
use common::*;
use relay_wire::*;

fn feed(b: &[u8]) {
    let _ = Client::decode(b);
    let _ = Server::decode(b);
}

#[test]
fn random_bytes_of_every_type() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for t in 0..=255u8 {
        for _ in 0..400 {
            let n = (rng.next() % 140) as usize;
            let mut b = rng.bytes(n);
            if !b.is_empty() {
                b[0] = t;
            }
            feed(&b);
        }
        // Just the type byte, and the type with a few bytes.
        feed(&[t]);
        feed(&[t, 0, 0, 0]);
        feed(&[t, 255, 255, 255, 255, 255, 255, 255, 255]);
    }
}

#[test]
fn random_bytes_of_any_length() {
    let mut rng = Rng(12345);
    for _ in 0..20_000 {
        let n = (rng.next() % 1200) as usize;
        feed(&rng.bytes(n));
    }
}

#[test]
fn valid_messages_cut_and_flipped() {
    let mut rng = Rng(777);
    let mut all: Vec<Vec<u8>> = all_client().iter().map(|m| m.encode().unwrap()).collect();
    all.extend(all_server().iter().map(|m| m.encode().unwrap()));
    for b in &all {
        for n in 0..=b.len() {
            feed(&b[..n]);
        }
        for _ in 0..500 {
            let mut c = b.clone();
            for _ in 0..1 + rng.next() % 3 {
                let i = (rng.next() % c.len() as u64) as usize;
                c[i] = (rng.next() >> 40) as u8;
            }
            feed(&c);
            // And cut as well.
            let n = (rng.next() % (c.len() as u64 + 1)) as usize;
            feed(&c[..n]);
        }
    }
}

#[test]
fn a_decoded_message_encodes_again() {
    // Whatever decodes also re-encodes (or says why not): nothing is held in
    // a state the encoder can't write.
    let mut rng = Rng(4242);
    let mut seen = 0;
    for _ in 0..30_000 {
        let n = (rng.next() % 130) as usize;
        let mut b = rng.bytes(n);
        if !b.is_empty() {
            b[0] = 1 + (rng.next() % 0x11) as u8;
        }
        if let Ok(m) = Client::decode(&b) {
            seen += 1;
            let _ = m.encode();
        }
        if !b.is_empty() {
            b[0] = 0x81 + (rng.next() % 0x11) as u8;
        }
        if let Ok(m) = Server::decode(&b) {
            let _ = m.encode();
        }
    }
    assert!(seen > 0);
}

#[test]
fn names_and_codes_never_panic() {
    let mut rng = Rng(99);
    for _ in 0..20_000 {
        let n = (rng.next() % 40) as usize;
        let s: String = (0..n)
            .map(|_| char::from_u32((rng.next() % 0x11_0000) as u32).unwrap_or('?'))
            .collect();
        let _ = check_name(&s);
        let _ = parse_code(&s);
        let _ = format_code(&s);
        let _ = valid_key(&s);
    }
    let mut rng = Rng(5);
    for n in 0..64 {
        let _ = generate_code(&rng.bytes(n));
    }
}
