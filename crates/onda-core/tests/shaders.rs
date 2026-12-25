//! Every shader must parse, validate, and translate to what each platform actually runs.
use naga::valid::{Capabilities, ValidationFlags, Validator};

fn check(name: &str, src: &str) {
    let m = naga::front::wgsl::parse_str(src).unwrap_or_else(|e| panic!("{}", e.emit_to_string_with_path(src, name)));
    let info = Validator::new(ValidationFlags::all(), Capabilities::empty()).validate(&m).unwrap_or_else(|e| panic!("{}", e.emit_to_string_with_path(src, name)));
    let mut out = String::new();
    let opt = naga::back::hlsl::Options { fake_missing_bindings: true, ..Default::default() };
    let po = Default::default();
    naga::back::hlsl::Writer::new(&mut out, &opt, &po).write(&m, &info, None).unwrap_or_else(|e| panic!("{name} to HLSL: {e:?}"));
    assert!(out.len() > 1000);
}

#[test]
fn shaders_are_valid() {
    let s = |f: &str| std::fs::read_to_string(format!("{}/src/shaders/{f}.wgsl", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let (c, w, d, p) = (s("common"), s("world"), s("dancer"), s("post"));
    check("post", &format!("{c}\n{p}"));
    check("world", &format!("{c}\n{w}"));
    check("dancer", &format!("{c}\n{w}\n{d}"));
}
