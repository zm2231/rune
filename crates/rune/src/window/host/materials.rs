use super::Host;

impl Host {
    pub(super) fn sync_paint_materials(&mut self) {
        #[cfg(any(target_os = "macos", all(target_os = "windows", feature = "windows-system-material")))]
        let native = self.win.as_ref().is_some_and(|l| l.native.materials.native());
        #[cfg(target_os = "macos")]
        {
            let paint = &mut self.app.rt_mut().paint;
            paint.set_native_materials(native);
            paint.set_compositor_dots(true);
        }
        #[cfg(all(target_os = "windows", feature = "windows-system-material"))]
        self.app.rt_mut().paint.set_windows_acrylic_materials(native);
    }

    #[cfg(target_os = "macos")]
    pub(super) fn native_materials_changed(&mut self) -> bool {
        let rt = self.app.rt();
        let Some(l) = self.win.as_mut() else { return false };
        let Some(surface) = l.surface.as_ref() else { return false };
        let hosting = !rt.paint.native_views().is_empty() || !rt.paint.compositor_dots().draws().is_empty();
        if hosting { l.native.hosts.attach(&l.window); }
        let materials = l.native.materials.update(rt.transparent, !rt.paint.materials().is_empty(), &l.window, surface);
        l.native.materials.set_hosts(surface, hosting) | materials
    }

    #[cfg(all(target_os = "windows", feature = "windows-system-material"))]
    pub(super) fn native_materials_changed(&mut self) -> bool {
        let device_type = self.gpu.as_ref().map(|(gpu, _)| gpu.adapter.get_info().device_type);
        let transparent = self.options.transparent;
        let window_backdrop = self.app.rt().window_backdrop();
        let found = !self.app.rt().paint.windows_material_draws().is_empty();
        let high_contrast = self.app.rt().system_contrast().is_some();
        let renderer_kind = self.app.rt().renderer_kind();
        let Some(l) = self.win.as_mut() else { return false };
        if !found && !l.native.materials.native() { return false; }
        let mut effects = crate::system_material::windows::current_policy();
        effects.high_contrast |= high_contrast;
        let hwnd = crate::platform::win32::hwnd(&l.window).map(|h| h as isize);
        let inputs = crate::system_material::windows::MaterialInputs {
            transparent,
            build: crate::platform::win32::dark_mode::windows_build(),
            swapchain: crate::render::Gpu::dx12_swapchain_kind(),
            alpha_mode: l.surface.is_some().then_some(l.config.alpha_mode),
            cpu_painter: l.native.mode.cpu_draws(),
            renderer_kind,
            device_type,
            window_backdrop,
            mode: l.native.materials.mode(),
            has_handover: l.native.mode.handover().is_some(),
            effects,
        };
        let native = &mut l.native;
        native.materials.update(hwnd, inputs, found, native.mode.handover_mut())
    }
}
