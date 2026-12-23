#[cfg(windows)]
mod imp {
    use crate::vr_overlay::gpu_ui::painter_d3d11::D3d11SurfaceTarget;

    pub struct Capture {
        pub(in crate::vr_overlay) target: D3d11SurfaceTarget,
    }

    pub(crate) struct Captured {
        pub shared_handle: usize,
    }

    impl Capture {
        pub(crate) fn new(width: u32, height: u32) -> Self {
            Self {
                target: D3d11SurfaceTarget::new(width, height),
            }
        }

        pub(crate) fn submitted(&mut self, frame: &Captured) -> Result<(), String> {
            self.target.submitted_handle(frame.shared_handle)
        }
    }
}

#[cfg(linux_vr)]
mod imp {
    #[cfg(target_arch = "x86_64")]
    use std::cell::RefCell;

    #[cfg(target_arch = "x86_64")]
    use crate::vr_overlay::gpu_ui::draw::DrawList;
    use crate::vr_overlay::renderer::Texture;

    pub struct Capture;

    pub(crate) enum Captured {
        Cpu(Texture),
        #[cfg(target_arch = "x86_64")]
        Gpu(RefCell<Option<DrawList>>),
    }

    impl Captured {
        pub(crate) fn cpu_texture(&self) -> Result<&Texture, String> {
            match self {
                Self::Cpu(texture) => Ok(texture),
                #[cfg(target_arch = "x86_64")]
                Self::Gpu(_) => Err("Expected CPU texture for OpenVR overlay upload".into()),
            }
        }
    }

    impl Capture {
        pub(in crate::vr_overlay) fn new(_width: u32, _height: u32) -> Self {
            Self
        }

        pub(crate) fn submitted(&mut self, _frame: &Captured) -> Result<(), String> {
            Ok(())
        }
    }
}

pub(crate) use imp::{Capture, Captured};
