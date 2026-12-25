use super::{Result, mdx::SHAPE};
use ort::{ep, ep::ExecutionProvider, session::Session, value::TensorRef};
use std::path::{Path, PathBuf};

pub(super) struct Model {
    path: PathBuf,
    session: Session,
    accelerated: bool,
}

fn session(path: &Path, accelerated: bool) -> Result<Session> {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let mut builder = Session::builder()?
        .with_intra_threads((cores / 2).clamp(1, 4))?
        .with_intra_op_spinning(false)?
        .with_memory_pattern(false)?;
    if accelerated {
        #[cfg(windows)]
        let device = ep::DirectML::default();
        #[cfg(target_os = "macos")]
        let device = ep::CoreML::default();
        #[cfg(not(any(windows, target_os = "macos")))]
        let device = ep::CUDA::default();
        if !device.is_available()? {
            return Err("No GPU provider".into());
        }
        builder = builder
            .with_parallel_execution(false)?
            .with_execution_providers([device.build().error_on_failure()])?;
    } else {
        // Release large intermediate feature maps as the network advances.
        builder = builder
            .with_execution_providers([ep::CPU::default().with_arena_allocator(false).build()])?;
    }
    Ok(builder.commit_from_file(path)?)
}

fn infer(session: &mut Session, spectrum: &mut [f32]) -> Result<()> {
    let input = TensorRef::from_array_view((SHAPE, &*spectrum))?;
    let outputs = session.run(ort::inputs![input])?;
    let (shape, values) = outputs[0].try_extract_tensor::<f32>()?;
    if **shape != SHAPE.map(|n| n as i64) || !values.iter().all(|x| x.is_finite()) {
        return Err("Invalid MDX-Net output".into());
    }
    spectrum.copy_from_slice(values);
    Ok(())
}

impl Model {
    pub(super) fn open(path: PathBuf) -> Result<Self> {
        let (session, accelerated) = match session(&path, true) {
            Ok(session) => (session, true),
            Err(_) => (session(&path, false)?, false),
        };
        Ok(Self {
            path,
            session,
            accelerated,
        })
    }

    pub(super) fn predict(&mut self, spectrum: &mut [f32]) -> Result<()> {
        // A provider can initialize successfully but run out of device
        // memory on the first batch. Retry the untouched input on CPU.
        match infer(&mut self.session, spectrum) {
            Err(_) if self.accelerated => {
                self.accelerated = false;
                self.session = session(&self.path, false)?;
                infer(&mut self.session, spectrum)
            }
            result => result,
        }
    }
}
