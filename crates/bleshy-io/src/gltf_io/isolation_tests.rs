use super::{GlbSnapshot, copy_glb, export_glb, import_gltf_or_glb, publish_glb};
use bleshy_core::{CancellationToken, ErrorCode};
use bleshy_geometry::primitives::{PrimitiveSpec, generate_primitive};
use bleshy_math::Transform;
use bleshy_scene::{MeshAsset, Scene};
use std::io::{Read, Write};

fn scene() -> Scene {
    let mut s = Scene::new("old");
    let mesh = generate_primitive(
        &PrimitiveSpec::Cube { size: 1.0 },
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    let id = s.add_mesh(MeshAsset::from_editable("cube", mesh));
    s.create_object(
        "original",
        Some(id),
        Transform::IDENTITY,
        None,
        &Default::default(),
    )
    .unwrap();
    s
}

#[test]
fn open_reader_keeps_the_previous_complete_export() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scene.glb");
    let mut s = scene();
    export_glb(&mut s, &path).unwrap();
    let original = std::fs::read(&path).unwrap();
    let mut reader = std::fs::File::open(&path).unwrap();
    s.objects.values_mut().next().unwrap().name = "replacement".into();
    let result = export_glb(&mut s, &path);
    let mut observed = Vec::new();
    reader.read_to_end(&mut observed).unwrap();
    assert!(
        observed == original,
        "existing reader saw a different revision"
    );
    drop(reader);
    if let Err(err) = result {
        assert!(cfg!(windows) && err.code == ErrorCode::IoError, "{err}");
        assert!(std::fs::read(&path).unwrap() == original);
        export_glb(&mut s, &path).unwrap();
    }
    assert!(
        import_gltf_or_glb(&path, &Default::default())
            .unwrap()
            .find_object_by_name("replacement")
            .is_some()
    );
}

// Synchronize at a real write boundary without relying on thread timing or file size.
struct AfterFirstWrite<'a, F>(&'a mut std::fs::File, Option<F>);

impl<F: FnOnce()> Write for AfterFirstWrite<'_, F> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let n = self.0.write(bytes)?;
        if let Some(callback) = self.1.take() {
            callback();
        }
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

#[test]
fn restore_and_edit_during_write_cannot_change_the_frozen_glb() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scene.glb");
    let mut s = scene();
    let mut history = bleshy_scene::SceneHistory::new(4);
    let checkpoint = history.create_checkpoint("old", &s);
    s.objects.values_mut().next().unwrap().name = "newer".into();
    let id = *s.objects.keys().next().unwrap();
    s.set_transform(id, Transform::from_translation(bleshy_math::Vec3::X))
        .unwrap();
    export_glb(&mut s, &path).unwrap();
    let reference = std::fs::read(&path).unwrap();
    let snapshot = GlbSnapshot::capture(&mut s).unwrap();
    let (started, ready) = std::sync::mpsc::channel();
    let (resume, wait) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let destination = &path;
        let writer = scope.spawn(move || {
            publish_glb(destination, |file| {
                let mut output = AfterFirstWrite(
                    file,
                    Some(|| {
                        started.send(()).unwrap();
                        wait.recv_timeout(std::time::Duration::from_secs(15))
                            .unwrap();
                    }),
                );
                snapshot.write_to(&mut output, &CancellationToken::new())
            })
        });
        ready.recv().unwrap();
        history.restore_checkpoint(checkpoint, &mut s).unwrap();
        assert_eq!(s.objects[&id].name, "original");
        s.set_transform(id, Transform::from_translation(bleshy_math::Vec3::Y))
            .unwrap();
        // A competing Studio copy publishes a different, complete revision first.
        let restored = dir.path().join("restored.glb");
        export_glb(&mut s, &restored).unwrap();
        copy_glb(&restored, &path).unwrap();
        assert!(std::fs::read(&path).unwrap() == std::fs::read(restored).unwrap());
        resume.send(()).unwrap();
        writer.join().unwrap().unwrap();
    });
    assert!(std::fs::read(&path).unwrap() == reference);
    let imported = import_gltf_or_glb(&path, &Default::default()).unwrap();
    let newer = imported.find_object_by_name("newer").unwrap();
    assert_eq!(
        imported.objects[&newer].local_transform.translation,
        bleshy_math::Vec3::X
    );
    assert_eq!(
        s.objects[&id].local_transform.translation,
        bleshy_math::Vec3::Y
    );
}

#[test]
fn cancellation_and_failed_writes_preserve_previous_file_and_clean_up() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scene.glb");
    let snapshot = GlbSnapshot::capture(&mut scene()).unwrap();
    let token = CancellationToken::new();
    snapshot.write(&path, &token).unwrap();
    let saved = std::fs::read(&path).unwrap();
    for cancel in [false, true] {
        let err = publish_glb(&path, |file| {
            if cancel {
                let mut output = AfterFirstWrite(file, Some(|| token.cancel()));
                snapshot.write_to(&mut output, &token)
            } else {
                file.write_all(b"partial")?;
                Err(std::io::Error::other("injected write failure").into())
            }
        })
        .unwrap_err();
        assert_eq!(
            err.code,
            if cancel {
                ErrorCode::Cancelled
            } else {
                ErrorCode::IoError
            }
        );
        assert!(std::fs::read(&path).unwrap() == saved);
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    }
}
