use std::{env, path::PathBuf};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        let resource = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap())
            .join("../../assets/branding/Wormland.res");
        println!("cargo:rerun-if-changed={}", resource.display());
        println!("cargo:rustc-link-arg-bin=worms3d={}", resource.display());
    }
}
