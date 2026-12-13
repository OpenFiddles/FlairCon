//! Backend selection + honest capability reporting.
//!
//! Order: Vulkan -> OpenGL/GLES -> CPU software. The SDK never
//! claims hardware acceleration it does not have: a software
//! Vulkan (lavapipe) or software GL (llvmpipe) adapter reports
//! `hardware_accelerated: false`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackendKind {
    Vulkan,
    OpenGl,
    Software,
}

impl BackendKind {
    pub fn name(&self) -> &'static str {
        match self {
            BackendKind::Vulkan => "Vulkan",
            BackendKind::OpenGl => "OpenGL",
            BackendKind::Software => "Software (CPU)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackendPreference {
    /// Vulkan, then OpenGL, then software.
    #[default]
    Auto,
    Vulkan,
    OpenGl,
    Software,
}

impl BackendPreference {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "vulkan" | "vk" => Some(Self::Vulkan),
            "opengl" | "gl" | "gles" => Some(Self::OpenGl),
            "software" | "cpu" | "soft" => Some(Self::Software),
            _ => None,
        }
    }

    /// Ordered list of backends to try for this preference.
    pub fn try_order(&self) -> &'static [BackendKind] {
        match self {
            Self::Auto => &[
                BackendKind::Vulkan,
                BackendKind::OpenGl,
                BackendKind::Software,
            ],
            Self::Vulkan => &[BackendKind::Vulkan, BackendKind::Software],
            Self::OpenGl => &[BackendKind::OpenGl, BackendKind::Software],
            Self::Software => &[BackendKind::Software],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Capabilities {
    pub backend: BackendKind,
    pub adapter_name: String,
    /// e.g. "DiscreteGpu", "IntegratedGpu", "Cpu", "VirtualGpu"
    pub device_type: String,
    pub hardware_accelerated: bool,
    pub max_texture_dimension_2d: u32,
}

impl Capabilities {
    pub fn software() -> Self {
        Self {
            backend: BackendKind::Software,
            adapter_name: "FlairCon CPU rasterizer".into(),
            device_type: "Cpu".into(),
            hardware_accelerated: false,
            max_texture_dimension_2d: 4096,
        }
    }
    pub fn summary(&self) -> String {
        format!(
            "{} | {} | {} | hw-accel: {}",
            self.backend.name(),
            self.adapter_name,
            self.device_type,
            self.hardware_accelerated
        )
    }
}

/// Is this adapter name/type a software renderer?
pub fn is_software_adapter(name: &str, device_type: &str) -> bool {
    let n = name.to_ascii_lowercase();
    device_type.eq_ignore_ascii_case("Cpu")
        || n.contains("llvmpipe")
        || n.contains("lavapipe")
        || n.contains("swiftshader")
        || n.contains("software")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn auto_prefers_vulkan_then_gl_then_software() {
        assert_eq!(
            BackendPreference::Auto.try_order(),
            &[
                BackendKind::Vulkan,
                BackendKind::OpenGl,
                BackendKind::Software
            ]
        );
    }
    #[test]
    fn parse_names() {
        assert_eq!(BackendPreference::parse("vk"), Some(BackendPreference::Vulkan));
        assert_eq!(BackendPreference::parse("GL"), Some(BackendPreference::OpenGl));
        assert_eq!(BackendPreference::parse("nope"), None);
    }
    #[test]
    fn software_detection_is_honest() {
        assert!(is_software_adapter("llvmpipe (LLVM 17)", "Cpu"));
        assert!(is_software_adapter("lavapipe", "Cpu"));
        assert!(!is_software_adapter("Mali-G31", "IntegratedGpu"));
        assert!(!is_software_adapter("AMD Radeon", "DiscreteGpu"));
    }
}
