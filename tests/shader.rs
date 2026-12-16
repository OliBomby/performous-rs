use performous_core::shader::{diagnostic, ffi::Stage, sources};
use std::fs;

#[test]
fn stereo_compiles_unmodified_geometry_then_pairs_of_expanded_sources() {
    for stereo in [true, false] {
        let all = sources(stereo);
        let (geometry, other) = all.split_at(if stereo { 4 } else { 0 });
        for s in geometry {
            assert_eq!(s.stage, Stage::Geometry);
            assert!(s.defines.is_empty());
            assert_eq!(s.file, "shaders/stereo3d.geom");
        }
        assert_eq!(other.len(), 8);
        for (i, pair) in other.as_chunks::<2>().0.iter().enumerate() {
            assert_eq!(pair[0].stage, Stage::Vertex);
            assert_eq!(pair[1].stage, Stage::Fragment);
            assert_eq!(
                pair[0].program,
                ["color", "texture", "3dobject", "dancenote"][i]
            );
            assert_eq!(pair[1].program, pair[0].program);
            assert_eq!(
                pair[0].file,
                if i == 3 {
                    "shaders/dancenote.vert"
                } else {
                    "shaders/core.vert"
                }
            );
            assert_eq!(pair[1].file, "shaders/core.frag");
        }
        for source in all {
            let path = format!("data/{}", source.file);
            let original = fs::read_to_string(&path).unwrap();
            let expected = original.replacen("//DEFINES", source.defines, 1) + "\0";
            assert_eq!(source.read(path.as_bytes()).unwrap(), expected.as_bytes());
        }
    }
}

#[test]
fn first_marker_and_first_nul_bound_the_expansion() {
    let path = std::env::temp_dir().join(format!("performous-shader-{}", std::process::id()));
    fs::write(&path, b"\xff//DEFINES//DEFINES\0ignored").unwrap();
    let name = path.as_os_str().as_encoded_bytes();
    let source = &sources(false)[0];
    assert_eq!(
        source.read(name).unwrap(),
        b"\xff#define ENABLE_VERTEX_COLOR\n//DEFINES\0"
    );
    fs::remove_file(&path).unwrap();
    assert!(source.read(name).is_err());
}

#[test]
fn driver_messages_have_no_extra_indent_after_a_final_newline() {
    assert_eq!(
        diagnostic(
            "texture",
            b"Vertex shader(s) linked, fragment shader(s) linked",
            " > "
        ),
        ""
    );
    assert_eq!(
        diagnostic("texture", b"first\nsecond\n", " > "),
        "Shader=texture: first\n > second\n"
    );
    let long = format!(
        "Vertex shader(s) linked, fragment shader(s) linked, geometry shader(s) linked.{}",
        "error".repeat(1024)
    );
    assert_eq!(
        diagnostic("color", long.as_bytes(), ""),
        format!("Shader=color: {long}")
    );
}
