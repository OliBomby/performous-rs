//! Fetch only on an explicit request. Pin the extracted native library and
//! model, and verify cached files again before loading them.
use super::{DecoderStop, OffVocalModel, Result};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tempfile::NamedTempFile;

const MDX: Asset = Asset {
    url: "https://github.com/TRvlvr/model_repo/releases/download/all_public_uvr_models/UVR-MDX-NET-Inst_HQ_3.onnx",
    member: None,
    name: "UVR-MDX-NET-Inst_HQ_3.onnx",
    limit: 66_759_214,
    digest: "317554b07fe1ea5279a77f2b1520a41ea4b93432560c4ffd08792c30fddf9adc",
};
const BS_ROFORMER: Asset = Asset {
    url: "https://huggingface.co/clementoeee/bs-roformer-ep317-onnx/resolve/df961e9ed446685edecd8db7f4afcf0e5aa04a04/bs_roformer_ep317.onnx",
    member: None,
    name: "bs_roformer_ep317.onnx",
    limit: 644_725_043,
    digest: "f478ec00943d1ea9c03af66bbf4f94d2e05dff28ba1348ec46836e7d05de8d53",
};
const RUNTIME: &str = "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.24.2/microsoft.ml.onnxruntime.1.24.2.nupkg";
const INTEL_MAC: &str = "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.22.0/microsoft.ml.onnxruntime.1.22.0.nupkg";
const DIRECTML: &str = "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime.directml/1.24.2/microsoft.ml.onnxruntime.directml.1.24.2.nupkg";

struct Asset {
    url: &'static str,
    member: Option<&'static str>,
    name: &'static str,
    limit: u64,
    digest: &'static str,
}

fn runtime() -> Result<Asset> {
    use std::env::consts::{ARCH, OS};
    let (url, member, digest) = match (OS, ARCH) {
        ("windows", "x86_64") => (
            DIRECTML,
            "runtimes/win-x64/native/onnxruntime.dll",
            "a2323bc49544645b911743052f1edce594e17df1e3423b71468c7386bc902f80",
        ),
        ("windows", "aarch64") => (
            DIRECTML,
            "runtimes/win-arm64/native/onnxruntime.dll",
            "c3dc84ec122a3ce2e69856260d731e697b1435ef00728d09843d872b77ca5e0f",
        ),
        ("linux", "x86_64") => (
            RUNTIME,
            "runtimes/linux-x64/native/libonnxruntime.so",
            "ffc84d48e845cf0b562ba4ea5ca32aaafc0d4069019fef4f63095b307d0270ad",
        ),
        ("linux", "aarch64") => (
            RUNTIME,
            "runtimes/linux-arm64/native/libonnxruntime.so",
            "e18fe095919d8613ead3a31ff78212bde4fad929418a9b48f49d61c829ed5c82",
        ),
        ("macos", "x86_64") => (
            INTEL_MAC,
            "runtimes/osx-x64/native/libonnxruntime.dylib",
            "c3b6c4eb78c7f4b52fb51bfff605176a01cee050f829326bb073ddd22fb42849",
        ),
        ("macos", "aarch64") => (
            RUNTIME,
            "runtimes/osx-arm64/native/libonnxruntime.dylib",
            "8e88284d3b4395b1e532831ac05eb0ffa3673a62df32349e1b0fd64542cb827d",
        ),
        _ => return Err("Set ORT_DYLIB_PATH to an installed ONNX Runtime library".into()),
    };
    Ok(Asset {
        url,
        member: Some(member),
        name: member.rsplit('/').next().unwrap(),
        limit: 40 << 20,
        digest,
    })
}

fn copy(mut reader: impl Read, out: &mut impl Write, limit: u64, stop: &DecoderStop) -> Result<()> {
    let mut buffer = [0; 65536];
    let mut total = 0;
    while !stop.stopped() {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            return Ok(());
        }
        total += n as u64;
        if total > limit {
            return Err("Separation download exceeds size limit".into());
        }
        out.write_all(&buffer[..n])?;
    }
    Err(io::Error::from(io::ErrorKind::Interrupted).into())
}

impl Asset {
    fn verify(&self, file: File, stop: &DecoderStop) -> Result<()> {
        let mut hash = Sha256::new();
        copy(file, &mut hash, self.limit, stop)?;
        if format!("{:x}", hash.finalize()) != self.digest {
            return Err(format!("Invalid checksum for {}", self.name).into());
        }
        Ok(())
    }

    fn fetch(&self, cache: &Path, stop: &DecoderStop) -> Result<PathBuf> {
        let path = cache.join(self.name);
        if path.try_exists()? {
            self.verify(File::open(&path)?, stop)?;
            return Ok(path);
        }
        // Allow slow connections more time for the 645 MB model.
        let timeout = Duration::from_secs(if self.limit > 128 << 20 { 3600 } else { 600 });
        let mut response = ureq::get(self.url)
            .config()
            .https_only(true)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_recv_response(Some(Duration::from_secs(15)))
            .timeout_global(Some(timeout))
            .build()
            .call()?;
        let body = response.body_mut().as_reader();
        let mut output = NamedTempFile::new_in(cache)?;
        if let Some(member) = self.member {
            let mut archive = tempfile::tempfile_in(cache)?;
            copy(body, &mut archive, 128 << 20, stop)?;
            archive.rewind()?;
            let mut zip = zip::ZipArchive::new(archive)?;
            copy(zip.by_name(member)?, output.as_file_mut(), self.limit, stop)?;
        } else {
            copy(body, output.as_file_mut(), self.limit, stop)?;
        }
        self.verify(output.reopen()?, stop)?;
        output.persist(&path)?;
        Ok(path)
    }
}

pub(super) fn prepare(cache: &Path, kind: OffVocalModel, stop: &DecoderStop) -> Result<PathBuf> {
    fs::create_dir_all(cache)?;
    let cache = dunce::canonicalize(cache)?;
    let library = match std::env::var_os("ORT_DYLIB_PATH") {
        Some(path) => PathBuf::from(path),
        None => runtime()?.fetch(&cache, stop)?,
    };
    // All transformer blocks run sequentially. Share the same few worker
    // threads across their sessions and let them sleep between requests.
    let runtime = ort::init_from(library)?;
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let pool = ort::environment::GlobalThreadPoolOptions::default()
        .with_intra_threads((cores / 2).clamp(1, 4))?
        .with_inter_threads(1)?
        .with_spin_control(false)?;
    runtime.with_global_thread_pool(pool).commit();
    if stop.stopped() {
        return Err(io::Error::from(io::ErrorKind::Interrupted).into());
    }
    let model = match kind {
        OffVocalModel::Mdx => MDX,
        OffVocalModel::BsRoformer => BS_ROFORMER,
    };
    model.fetch(&cache, stop)
}
