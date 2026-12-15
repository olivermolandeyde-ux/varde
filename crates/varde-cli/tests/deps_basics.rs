// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V13.1: SHA-256 and versions.

use varde_cli::semver::{Requirement, Version};
use varde_cli::sha256;

#[test]
fn sha256_matches_the_nist_vectors() {
    assert_eq!(
        sha256::hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256::hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256::hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    assert_eq!(
        sha256::hex(
            b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu"
        ),
        "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1"
    );
    let million = vec![b'a'; 1_000_000];
    assert_eq!(
        sha256::hex(&million),
        "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
    );
}

#[test]
fn sha256_padding_is_right_at_every_length_near_a_block_edge() {
    // Reference digests of `a` repeated n times, n around the 55/56/63/64 edges,
    // made with `printf 'a%.0s' $(seq n) | sha256sum`.
    let want = [
        (
            55,
            "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318",
        ),
        (
            56,
            "b35439a4ac6f0948b6d6f9e3c6af0f5f590ce20f1bde7090ef7970686ec6738a",
        ),
        (
            63,
            "7d3e74a05d7db15bce4ad9ec0658ea98e3f06eeecf16b4c6fff2da457ddc2f34",
        ),
        (
            64,
            "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb",
        ),
        (
            65,
            "635361c48bb9eab14198e76ea8ab7f1a41685d6ad62aa9146d301d4f17eb0ae0",
        ),
    ];
    for (n, hex) in want {
        assert_eq!(sha256::hex(&vec![b'a'; n]), hex, "{n} bytes");
    }
}

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

fn req(text: &str) -> Requirement {
    Requirement::parse(text).unwrap()
}

#[test]
fn versions_parse_print_and_sort() {
    assert_eq!(v("1.2.3").to_string(), "1.2.3");
    let mut all = vec![v("1.10.0"), v("1.2.0"), v("0.9.9"), v("1.2.10"), v("1.2.9")];
    all.sort();
    let shown: Vec<String> = all.iter().map(|x| x.to_string()).collect();
    assert_eq!(shown, ["0.9.9", "1.2.0", "1.2.9", "1.2.10", "1.10.0"]);
    for bad in [
        "", "1", "1.2", "1.2.3.4", "01.2.3", "1.-2.3", "a.b.c", "1.2.x", "1..3", " 1.2.3",
    ] {
        assert!(Version::parse(bad).is_err(), "{bad:?}");
    }
    assert!(Version::parse("1.2.99999999999").is_err());
}

#[test]
fn every_kind_of_requirement_means_what_it_says() {
    let cases = [
        ("*", ["0.0.1", "9.9.9"].as_slice(), ["x"].as_slice()),
        ("=1.2.3", &["1.2.3"], &["1.2.4", "1.2.2"]),
        ("^1.2", &["1.2.0", "1.9.9"], &["1.1.9", "2.0.0", "0.9.0"]),
        ("1.2.3", &["1.2.3", "1.5.0"], &["1.2.2", "2.0.0"]),
        ("^0.3", &["0.3.0", "0.3.9"], &["0.4.0", "0.2.9", "1.0.0"]),
        ("^0.0.5", &["0.0.5"], &["0.0.6", "0.0.4"]),
        ("~1.2", &["1.2.0", "1.2.9"], &["1.3.0", "1.1.9", "2.2.0"]),
        (">=1.4", &["1.4.0", "2.0.0", "10.0.0"], &["1.3.9"]),
        ("^1", &["1.0.0", "1.9.0"], &["2.0.0", "0.9.9"]),
    ];
    for (r, yes, no) in cases {
        let r = req(r);
        for x in yes {
            assert!(r.matches(v(x)), "{r} should take {x}");
        }
        for x in no.iter().filter(|x| **x != "x") {
            assert!(!r.matches(v(x)), "{r} should refuse {x}");
        }
    }
}

#[test]
fn the_best_version_is_the_highest_one_that_fits() {
    let all = [v("1.0.0"), v("1.4.2"), v("1.10.0"), v("2.0.0"), v("0.9.0")];
    assert_eq!(req("^1.2").best(&all), Some(v("1.10.0")));
    assert_eq!(req("~1.4").best(&all), Some(v("1.4.2")));
    assert_eq!(req("^3.0").best(&all), None);
    assert_eq!(req("*").best(&all), Some(v("2.0.0")));
    assert_eq!(req("^1.2").to_string(), "^1.2.0");
    for bad in ["", "^", ">=", "^x", "=1.2", "1.2.3.4", "^1.2.3.4", ">1.2"] {
        assert!(Requirement::parse(bad).is_err(), "{bad:?}");
    }
}
