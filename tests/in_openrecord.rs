//! The plugin in OpenRecord's own plugin host: packaged, signed, installed
//! and run as a user would have it, with the rights and the memory OpenRecord
//! leaves a plugin. A phone made of a few lines sends it pictures, on this
//! computer only.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{code_of, is_red_and_blue, record, Line};
use openrecord_application::ports::plugin_host::PluginHostPort;
use openrecord_application::ports::plugin_pictures::{PluginPicture, PluginPictures, PluginView};
use openrecord_domain::plugin::PluginId;
use openrecord_media_core::VideoFrame;
use openrecord_plugins::host::{HostConfig, PackageHost};
use openrecord_plugins::manifest::Target;
use openrecord_plugins::pack::pack;
use openrecord_plugins::runtime::PluginRuntime;
use openrecord_plugins::signature::SigningKey;
use openrecord_plugins::trust::{Publisher, TrustStore};

const PATIENCE: Duration = Duration::from_secs(60);
const JPEG: &[u8] = include_bytes!("data/red-blue.jpg");
const KEY: &[u8] = include_bytes!("data/red-blue-key.h264");

struct Installed {
    runtime: PluginRuntime,
    id: PluginId,
    start: Instant,
}

impl Installed {
    fn new() -> Self {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("in-openrecord");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let key = SigningKey::from_seed(&[7; 32]);
        let program = PathBuf::from(env!("CARGO_BIN_EXE_mobile-camera"));
        let programs = [(Target::current().unwrap(), program)];
        let description = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin.json");
        let package = pack(&description, &programs, &root.join("package"), &key).unwrap();
        let publisher = Publisher {
            name: "The test".into(),
            key: key.public_key(),
            id_prefix: None,
        };
        let trust = TrustStore::new(None, vec![publisher]).unwrap();
        let config = HostConfig::new(root.join("data"), trust);
        // The rights OpenRecord takes away from a plugin on Windows.
        #[cfg(windows)]
        let config = config.with_launcher(Arc::new(
            openrecord_platform::plugin_launcher::SystemPluginLauncher,
        ));
        let host = PackageHost::open(config).unwrap();
        let review = host.review(&package).unwrap();
        let id = review.manifest.id.clone();
        assert_eq!(id.to_string(), mobile_camera::plugin::ID);
        let asked = review.manifest.capabilities.clone();
        host.install(review, &asked).unwrap();
        Self {
            runtime: PluginRuntime::new(Arc::new(host), Arc::default()),
            id,
            start: Instant::now(),
        }
    }

    /// Ask as a scene does, at each frame, until `done` with the picture.
    fn look<T>(
        &self,
        view: &PluginView,
        what: &str,
        mut done: impl FnMut(&[u8], u32, u32) -> Option<T>,
    ) -> T {
        let deadline = Instant::now() + PATIENCE;
        loop {
            self.runtime.want(view, self.start.elapsed());
            if let PluginPicture::Frame(VideoFrame::Cpu {
                data,
                width,
                height,
                ..
            }) = self.runtime.shown(view).1
            {
                if let Some(found) = done(&data, width, height) {
                    return found;
                }
            }
            assert!(
                Instant::now() < deadline,
                "{what} never came: {:?}",
                self.runtime.installed().unwrap()[0].status
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[test]
fn a_phone_is_a_source_of_openrecord() {
    let plugin = Installed::new();
    plugin.runtime.set_enabled(&plugin.id, true).unwrap();
    let deadline = Instant::now() + PATIENCE;
    while plugin.runtime.settings(&plugin.id).is_empty() {
        assert!(Instant::now() < deadline, "no setting was offered");
        std::thread::sleep(Duration::from_millis(10));
    }
    let view = PluginView {
        plugin: plugin.id.clone(),
        settings: [("address".to_owned(), "127.0.0.1".to_owned())].into(),
        place: None,
    };
    // The first code may be for the address of the network, drawn before
    // the address asked for here is taken.
    const HERE: &str = "https://localhost:";
    let code = plugin.look(&view, "the code of this computer", |rgba, width, height| {
        code_of(rgba, width, height).filter(|code| code.starts_with(HERE))
    });
    let port = code[HERE.len()..].split('/').next();
    let mut line = Line::to(port.unwrap().parse().unwrap()).unwrap();
    let run = line.join(&code).unwrap().expect("the code opens the door");
    line.feed(&run, 1, &record(1, 0, 0.0, JPEG)).unwrap();
    plugin.look(&view, "a JPEG picture", |rgba, width, height| {
        ((width, height) == (32, 16) && is_red_and_blue(rgba, width)).then_some(())
    });
    if mobile_camera::decode::H264 {
        line.feed(&run, 2, &record(2, 1, 0.0, KEY)).unwrap();
        plugin.look(&view, "an H.264 picture", |rgba, width, height| {
            ((width, height) == (320, 180) && is_red_and_blue(rgba, width)).then_some(())
        });
    }
    plugin.runtime.shut_down();
    assert!(line.get("/").is_err(), "the port closed with the plugin");
}
