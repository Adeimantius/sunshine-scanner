use sunshine_core::state::{Asset, Assets};
use tauri::{AssetResolver, Runtime};

/// Serves the built interface that Tauri embedded in the executable (the `dist` folder).
///
/// The same files are served to the app window and to browsers on the home network, so there is
/// one copy of the interface and one way to reach it.
pub struct TauriAssets<R: Runtime>(AssetResolver<R>);

impl<R: Runtime> TauriAssets<R> {
    pub fn new(resolver: AssetResolver<R>) -> Self {
        TauriAssets(resolver)
    }
}

impl<R: Runtime> Assets for TauriAssets<R> {
    fn get(&self, path: &str) -> Option<Asset> {
        self.0
            .get_for_scheme(format!("/{path}"), false)
            .map(|a| Asset {
                bytes: a.bytes,
                mime: a.mime_type,
            })
    }
}
