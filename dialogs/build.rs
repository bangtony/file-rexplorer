fn main() {
    // COM's DllGetClassObject / DllCanUnloadNow are looked up with GetProcAddress, never
    // imported: the linker's "should be PRIVATE" note (LNK4104) does not apply.
    println!("cargo:rustc-cdylib-link-arg=/IGNORE:4104");
}
