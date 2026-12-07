fn main() {
    println!("cargo:rustc-link-arg-bins=-Wl,--enable-new-dtags,-rpath,/opt/lib/bread-app-runtime");
}
