//! Optional driver probe. No Vulkan loader is required by a default build.
use ash::{vk, Entry};
use std::ffi::CStr;

pub struct Adapter {
    pub name: String,
    pub api: u32,
    pub driver: u32,
    pub graphics: bool,
    pub swapchain: bool,
    pub hardware_buffer: bool,
    pub sync_fd: bool,
}
pub fn adapters() -> Result<Vec<Adapter>, String> {
    // No feature or extension is enabled just because the loader is installed.
    unsafe {
        let entry = Entry::load().map_err(|_| "No Vulkan loader")?;
        let info = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_0);
        let spec = vk::InstanceCreateInfo::default().application_info(&info);
        let instance = entry
            .create_instance(&spec, None)
            .map_err(|_| "Vulkan instance failed")?;
        let result = instance.enumerate_physical_devices().and_then(|devices| {
            devices
                .into_iter()
                .map(|gpu| {
                    let p = instance.get_physical_device_properties(gpu);
                    let queues = instance.get_physical_device_queue_family_properties(gpu);
                    let extensions = instance.enumerate_device_extension_properties(gpu)?;
                    let has = |name: &CStr| {
                        extensions
                            .iter()
                            .any(|e| CStr::from_ptr(e.extension_name.as_ptr()) == name)
                    };
                    Ok(Adapter {
                        name: CStr::from_ptr(p.device_name.as_ptr())
                            .to_string_lossy()
                            .into_owned(),
                        api: p.api_version,
                        driver: p.driver_version,
                        graphics: queues.iter().any(|q| {
                            q.queue_count > 0 && q.queue_flags.contains(vk::QueueFlags::GRAPHICS)
                        }),
                        swapchain: has(c"VK_KHR_swapchain"),
                        hardware_buffer: has(c"VK_ANDROID_external_memory_android_hardware_buffer"),
                        sync_fd: has(c"VK_KHR_external_semaphore_fd"),
                    })
                })
                .collect::<Result<Vec<_>, vk::Result>>()
        });
        instance.destroy_instance(None);
        result.map_err(|_| "Device enumeration failed".into())
    }
}
