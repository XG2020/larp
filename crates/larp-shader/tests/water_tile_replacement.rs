use std::path::Path;
use std::process::Command;

/// A finished tile takes one slot even when neighboring tiles leave the light loop at
/// different iterations. The two list counters are independent of host wave width.
#[test]
#[ignore = "requires dxc.exe to compile and disassemble the water tile replacement"]
fn each_water_tile_reserves_one_slot() {
    let dxc = std::env::var_os("DXC").unwrap_or_else(|| "dxc".into());
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../shaders/replace/1aa247ed3653b616.compute.hlsl");

    for heap in [1_000_000, 2_097_152] {
        let path = std::env::temp_dir().join(format!(
            "larp-water-tiles-{}-{heap}.dxil",
            std::process::id()
        ));
        let compile = Command::new(&dxc)
            .args([
                "-nologo",
                "-T",
                "cs_6_6",
                "-E",
                "main",
                "-HV",
                "2021",
                "-O3",
                "-Qstrip_reflect",
            ])
            .arg(format!("-DLARP_VIEW_HEAP_SIZE={heap}u"))
            .arg(&source)
            .arg("-Fo")
            .arg(&path)
            .output()
            .expect("run dxc");
        if !compile.status.success() {
            let _ = std::fs::remove_file(&path);
            panic!(
                "compile water tiles (heap {heap}): {}",
                String::from_utf8_lossy(&compile.stderr)
            );
        }
        let dump = Command::new(&dxc).arg("-dumpbin").arg(&path).output();
        std::fs::remove_file(path).expect("remove water tile DXIL");
        let dump = dump.expect("run dxc -dumpbin");
        assert!(
            dump.status.success(),
            "disassemble water tiles (heap {heap}): {}",
            String::from_utf8_lossy(&dump.stderr)
        );

        let listing = String::from_utf8(dump.stdout).expect("DXIL listing");
        assert!(
            !listing.contains("@dx.op.wave"),
            "water tiles depend on host wave operations"
        );
        let mut reserves_slot = false;
        let mut marks_tile = false;
        for line in listing.lines() {
            let Some((_, args)) = line.split_once("call i32 @dx.op.atomicBinOp.i32(") else {
                continue;
            };
            let args: Vec<_> = args
                .split_once(')')
                .expect("atomic arguments")
                .0
                .split(", ")
                .collect();
            match args.as_slice() {
                // DXIL AtomicBinOp Add increments a list's counter by one for this tile.
                [_, _, "i32 0", _, _, _, value] => {
                    assert_eq!(
                        *value, "i32 1",
                        "a water tile must reserve exactly one slot"
                    );
                    reserves_slot = true;
                }
                // DXIL AtomicBinOp Or preserves other tiles' bits in the output mask.
                [_, _, "i32 2", _, _, _, _] => marks_tile = true,
                _ => {}
            }
        }
        assert!(reserves_slot, "missing an atomic reservation (heap {heap})");
        assert!(
            marks_tile,
            "missing an atomic output-mask update (heap {heap})"
        );
    }
}
