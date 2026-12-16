#![forbid(unsafe_code)]
use sds_rs::Sds;
use std::hint::black_box;
use std::time::Instant;

fn append(iterations: usize, samples: usize) {
    const CHUNK: &[u8; 64] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ_\0";
    for _ in 0..samples {
        let start = Instant::now();
        let mut checksum = 0u64;
        for _ in 0..iterations {
            let mut value = Sds::new_len(b"");
            for _ in 0..100 {
                value.cat_len(CHUNK);
            }
            checksum += (value.len()
                + value.alloc_size()
                + value.avail()
                + value.as_bytes()[value.len() - 1] as usize) as u64;
            black_box(&value);
        }
        println!(
            "rust,append,{:.9},{iterations},{checksum}",
            start.elapsed().as_secs_f64()
        );
    }
}
fn edit(iterations: usize, samples: usize) {
    for _ in 0..samples {
        let start = Instant::now();
        let mut checksum = 0u64;
        for _ in 0..iterations {
            let mut value = Sds::new("  hello dynamic strings  ");
            value.make_room_for(4096);
            value.spare_mut()[..10].fill(b'x');
            value.incr_len(10);
            value.trim(b" x");
            value.range(1, -1);
            value.remove_free_space();
            checksum +=
                (value.len() + value.alloc_size() + value.avail() + value.as_bytes()[0] as usize)
                    as u64;
            checksum += match value.kind() {
                sds_rs::SdsType::Type5 => 0,
                sds_rs::SdsType::Type8 => 1,
                sds_rs::SdsType::Type16 => 2,
                sds_rs::SdsType::Type32 => 3,
                sds_rs::SdsType::Type64 => 4,
            };
            black_box(&value);
        }
        println!(
            "rust,edit,{:.9},{iterations},{checksum}",
            start.elapsed().as_secs_f64()
        );
    }
}
fn split(iterations: usize, samples: usize) {
    const INPUT: &[u8] = b"alpha,beta,gamma,delta,epsilon,zeta,eta,theta,iota,kappa,lambda,mu";
    for _ in 0..samples {
        let start = Instant::now();
        let mut checksum = 0u64;
        for _ in 0..iterations {
            let tokens = Sds::split_len(INPUT, b",").unwrap();
            for token in &tokens {
                checksum += (token.len() + token.alloc_size()) as u64;
            }
            checksum += tokens.len() as u64;
            black_box(&tokens);
        }
        println!(
            "rust,split,{:.9},{iterations},{checksum}",
            start.elapsed().as_secs_f64()
        );
    }
}
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        std::process::exit(2);
    }
    let iterations: usize = args[1].parse().unwrap();
    let samples: usize = args[2].parse().unwrap();
    assert!(iterations > 0 && samples > 0);
    append(iterations, samples);
    edit(iterations, samples);
    split(iterations, samples);
}
