//! Model files, downloaded once into a cache directory.

use std::fs;
use std::io;
use std::path::PathBuf;

use crate::recognize::Error;

/// `$CALAMUS_HANDWRITING_CACHE`, else `~/Library/Caches/calamus-handwriting`
/// on Apple platforms and `$XDG_CACHE_HOME` (or `~/.cache`) elsewhere.
pub fn cache_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("CALAMUS_HANDWRITING_CACHE") {
        return dir.into();
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| ".".into()));
    let base = if cfg!(target_vendor = "apple") {
        home.join("Library/Caches")
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".cache"))
    };
    base.join("calamus-handwriting")
}

/// The file at `url`, saved as `cache_dir()/name` the first time.
pub fn cached(url: &str, name: &str) -> Result<PathBuf, Error> {
    let path = cache_dir().join(name);
    if path.exists() {
        return Ok(path);
    }
    fs::create_dir_all(path.parent().expect("has a parent")).map_err(Error::setup)?;
    eprintln!("downloading {url}");
    let mut response = ureq::get(url)
        .call()
        .map_err(|e| Error::Setup(format!("{url}: {e}")))?;
    let partial = path.with_extension("partial");
    let mut file = fs::File::create(&partial).map_err(Error::setup)?;
    io::copy(&mut response.body_mut().as_reader(), &mut file).map_err(Error::setup)?;
    fs::rename(&partial, &path).map_err(Error::setup)?;
    Ok(path)
}
