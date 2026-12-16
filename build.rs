use std::path::Path;
use std::process::Command;

fn main() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out_dir = std::env::var("OUT_DIR").unwrap();
    let helper_out = Path::new(&out_dir).join("adva-speech");
    let is_mac = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos");
    println!("cargo:rerun-if-changed=Info.plist");
    println!("cargo:rerun-if-changed=helper/speech.swift");

    if is_mac {
        // Embed Info.plist into the program so macOS knows why it asks for the
        // microphone and speech recognition (needed even without an .app bundle).
        let plist = manifest.join("Info.plist");
        println!("cargo:rustc-link-arg=-Wl,-sectcreate,__TEXT,__info_plist,{}", plist.display());

        // The typing helper is built once and then kept as-is (macOS ties the
        // Accessibility permission to its exact bytes), so only build it if missing.
        let typing = manifest.join("helper/bin/adva-flow-typing");
        if !typing.exists() {
            let _ = std::fs::create_dir_all(manifest.join("helper/bin"));
            let _ = Command::new("xcrun")
                .args(["clang", "-O2", "-mmacosx-version-min=11.0", "-framework", "ApplicationServices", "-framework", "CoreFoundation"])
                .arg(manifest.join("helper/typing.c"))
                .arg("-o")
                .arg(&typing)
                .arg(format!("-Wl,-sectcreate,__TEXT,__info_plist,{}", manifest.join("helper/typing-Info.plist").display()))
                .status();
        }

        // Build the Swift helper that uses Apple's newer dictation engine
        // (SpeechAnalyzer). If Swift isn't available the app falls back to the
        // classic recogniser, so a failure here is only a warning.
        let status = Command::new("xcrun")
            .args(["swiftc", "-O", "-parse-as-library", "-target", "arm64-apple-macos26.0"])
            .arg(manifest.join("helper/speech.swift"))
            .arg("-o")
            .arg(&helper_out)
            .args(["-Xlinker", "-sectcreate", "-Xlinker", "__TEXT", "-Xlinker", "__info_plist", "-Xlinker"])
            .arg(&plist)
            .status();
        match status {
            Ok(s) if s.success() => return,
            Ok(s) => println!("cargo:warning=Swift speech helper not built ({s}); using the classic recogniser"),
            Err(e) => println!("cargo:warning=Swift compiler not found ({e}); using the classic recogniser"),
        }
    }
    // Empty placeholder: the app sees there is no helper.
    let _ = std::fs::write(&helper_out, b"");
}
