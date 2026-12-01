//! Python bindings: `vicerpf.Archive(path, exe=None, names=None)`.
//!
//! ```python
//! import vicerpf
//! a = vicerpf.Archive(r"H:\GTA6\GTA6.Xbox.v1.0.2.1\common.rpf")
//! for e in a.entries():            # dicts: name, hash, type, size, stored, encrypted, archive
//!     print(e["name"], e["size"])
//! data = a.read("data/version.txt")  # bytes; a name, a shown name with extension, or 16 hex digits
//! inner = a.open("data/credits/credits.rpf")  # a nested archive
//! ```

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vicerpf_core::{exe::Exe, hash, names::Names, rpf};

fn err(e: anyhow::Error) -> PyErr {
    PyValueError::new_err(format!("{e:#}"))
}

#[pyclass]
struct Archive {
    exe: Arc<Exe>,
    names: Arc<Names>,
    a: rpf::Archive,
}

impl Archive {
    fn shown(&self, e: &rpf::Entry) -> String {
        let base = self.names.get(e.name).map_or_else(|| format!("{:016x}", e.name), str::to_string);
        match e.ty.and_then(|t| self.exe.ext(t)) { Some(x) => format!("{base}.{x}"), None => base }
    }

    fn entry(&self, name: &str) -> PyResult<&rpf::Entry> {
        let lower = name.to_ascii_lowercase();
        self.a
            .entries
            .iter()
            .find(|e| {
                let stem = e.ty.and_then(|t| self.exe.ext(t)).and_then(|x| lower.strip_suffix(&format!(".{x}"))).unwrap_or(&lower);
                hash::name64(stem) == e.name || (stem.len() == 16 && u64::from_str_radix(stem, 16).ok() == Some(e.name))
            })
            .ok_or_else(|| PyValueError::new_err(format!("{name} is not in {}", self.a.label)))
    }
}

#[pymethods]
impl Archive {
    /// Opens an archive file. `exe`: the game executable (default: found above the archive);
    /// `names`: a name list (default: vicerpf's, as `vicerpf names build` writes it).
    #[new]
    #[pyo3(signature = (path, exe=None, names=None))]
    fn new(path: PathBuf, exe: Option<PathBuf>, names: Option<PathBuf>) -> PyResult<Self> {
        let exe_path = match exe { Some(p) => p, None => Exe::find(&path).map_err(err)? };
        let exe = Arc::new(Exe::load(&exe_path).map_err(err)?);
        let names = Arc::new(Names::load(names.or_else(Names::default_path)).map_err(err)?);
        let a = rpf::Archive::open(&exe, &path).map_err(err)?;
        Ok(Archive { exe, names, a })
    }

    /// The entries, as dicts.
    fn entries<'py>(&self, py: Python<'py>) -> PyResult<Vec<Bound<'py, PyDict>>> {
        self.a
            .entries
            .iter()
            .map(|e| {
                let d = PyDict::new(py);
                d.set_item("name", self.shown(e))?;
                d.set_item("hash", format!("{:016x}", e.name))?;
                d.set_item("type", e.ty.and_then(|t| self.exe.ext(t)))?;
                d.set_item("size", e.size)?;
                d.set_item("stored", e.stored)?;
                d.set_item("encrypted", e.cipher.is_some())?;
                d.set_item("archive", self.a.is_archive(e))?;
                Ok(d)
            })
            .collect()
    }

    /// An entry's decoded bytes.
    fn read<'py>(&self, py: Python<'py>, name: &str) -> PyResult<Bound<'py, PyBytes>> {
        let e = self.entry(name)?;
        let data = self.a.read(&self.exe, e).map_err(err)?;
        Ok(PyBytes::new(py, &data))
    }

    /// A nested archive.
    fn open(&self, name: &str) -> PyResult<Archive> {
        let e = self.entry(name)?;
        let a = self.a.nested(&self.exe, e, &self.shown(e)).map_err(err)?;
        Ok(Archive { exe: self.exe.clone(), names: self.names.clone(), a })
    }

    fn __len__(&self) -> usize {
        self.a.entries.len()
    }

    fn __repr__(&self) -> String {
        format!("<vicerpf.Archive {} ({} entries)>", self.a.label, self.a.entries.len())
    }
}

/// The name hashes of RPF9: low 64 bits of MurmurHash3 x64_128 of the lowercase name, and its joaat.
#[pyfunction]
fn name_hash(name: &str) -> (u64, u32) {
    (hash::name64(name), hash::joaat(name))
}

/// The game executable above `path`.
#[pyfunction]
fn find_exe(path: PathBuf) -> PyResult<PathBuf> {
    Exe::find(Path::new(&path)).map_err(err)
}

#[pymodule]
fn vicerpf(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Archive>()?;
    m.add_function(wrap_pyfunction!(name_hash, m)?)?;
    m.add_function(wrap_pyfunction!(find_exe, m)?)?;
    Ok(())
}
