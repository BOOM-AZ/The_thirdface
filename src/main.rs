use glfw::{Action, ClientApiHint, Key, WindowEvent, WindowHint, WindowMode};

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct CameraUniform {
    inv_view: [[f32; 4]; 4],
}

// create camera matrix
fn build_camera_matrix(pos: [f32; 3], yaw: f32, pitch: f32) -> [[f32; 4]; 4] {
    let rot = glam::Quat::from_euler(glam::EulerRot::YXZ, yaw, pitch, 0.0);
    glam::Mat4::from_rotation_translation(rot, pos.into()).to_cols_array_2d()
}


fn main() {
    // init glfw
    let mut glfw = glfw::init(glfw::fail_on_errors).unwrap();
    glfw.window_hint(WindowHint::ClientApi(ClientApiHint::NoApi));

    let (mut window, events) = glfw
        .create_window(800, 600, "anirust", WindowMode::Windowed)
        .expect("NO WINDOW, FUCK YOU");
    window.set_key_polling(true);
    window.set_framebuffer_size_polling(true);
    window.set_cursor_pos_polling(true);
    window.set_mouse_button_polling(true);
    window.set_scroll_polling(true);
    window.set_char_polling(true);


    // wgpu instance and surface
    let instance = wgpu::Instance::default();
    
    // ????
    use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

    let raw_window_handle = window.window_handle().unwrap().as_raw();
    let raw_display_handle = window.display_handle().ok().map(|h| h.as_raw());

    let surface = unsafe {
        instance
            .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle,
                raw_window_handle,
            })
            .unwrap()
    };

    // get adapt and device
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        compatible_surface: Some(&surface),
        ..Default::default()
    }))
    .expect("Failed to find an appropriate adapter");

    let (device, queue) = pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits {
                max_buffer_size: adapter.limits().max_buffer_size,
                max_storage_buffer_binding_size: adapter.limits().max_storage_buffer_binding_size,
                ..wgpu::Limits::default()
            },
            ..Default::default()
        },
    ))
    .expect("NO DEVICE, FUCK YOU");

    // surface config
    let (width, height) = window.get_framebuffer_size();
    let mut config = surface
        .get_default_config(&adapter, width as u32, height as u32)
        .expect("Surface isn't supported by the adapter.");
    
    config.format = wgpu::TextureFormat::Rgba16Float;
    config.usage |= wgpu::TextureUsages::COPY_DST;
    config.present_mode = wgpu::PresentMode::AutoNoVsync;
    surface.configure(&device, &config);

    // ???? something
    use wgpu::util::DeviceExt;
    use noise::{NoiseFn, Perlin};

    // 1D array of ints for voxels data maybe
    let size = 128;
    let mut int_data: Vec<i32> = Vec::with_capacity((size * size * size) as usize);

    // perlin
    let perlin = Perlin::new(42);
    let freq = 0.001;

    for x in 0..size {
        for z in 0..size {

            let n = perlin.get([x as f64 * freq, z as f64 * freq]);
            let height = (((n + 1.0) * 0.5) * size as f64) as i32;

            for y in 0..size {
                let voxel = if y <= height { 1 } else { 0 };
                int_data.push(voxel);
            }
        }
    }

    let int_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Int Array Buffer"),
        contents: bytemuck::cast_slice(&int_data),
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
    });

    // cam
    let mut camera_data = CameraUniform {
        inv_view: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
    };

    let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Camera Uniform Buffer"),
        contents: bytemuck::cast_slice(&[camera_data]),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });


    // output texture
    let create_storage_tex = |w: u32, h: u32| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Compute Output Texture"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    };
    let mut storage_tex = create_storage_tex(config.width, config.height);

    // compute
    let compute_shader = device.create_shader_module(wgpu::include_wgsl!("compute.wgsl"));
    let compute_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("Pixel Compute Pipeline"),
        layout: None,
        module: &compute_shader,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });

    let make_bind_group = |tex: &wgpu::Texture| {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Compute Bind Group"),
            layout: &compute_pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: int_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &tex.create_view(&wgpu::TextureViewDescriptor::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: camera_buffer.as_entire_binding(),
                },
            ],
        })
    };
    let mut bind_group = make_bind_group(&storage_tex);

    // init imgui
    let mut imgui = imgui::Context::create();
    imgui.set_ini_filename(None);

    let renderer_config = imgui_wgpu::RendererConfig {
        texture_format: config.format,
        ..imgui_wgpu::RendererConfig::new()
    };
    let mut imgui_renderer =
        imgui_wgpu::Renderer::new(&mut imgui, &device, &queue, renderer_config);
    let mut last_frame = std::time::Instant::now();


    // camera
    let mut cam_pos = [0.0_f32, 0.0, 5.0];
    let mut yaw = 0.0_f32;
    let mut pitch = 0.0_f32;

    let mut last_cursor: Option<(f64, f64)> = None;
    let mut looking = false;
    let sensitivity = 0.003_f32;


    // time
    let start_time = std::time::Instant::now();

    // MAIN LOOP
    while !window.should_close() {
        let now = std::time::Instant::now();
        let frame_duration = now - last_frame;
        last_frame = now;

        let delta = frame_duration.as_secs_f64().min(0.1);

        glfw.poll_events();

        for (_, event) in glfw::flush_messages(&events) {
            match event {
                WindowEvent::Key(Key::Escape, _, Action::Press, _) => {
                    looking = false;
                    window.set_cursor_mode(glfw::CursorMode::Normal);
                }
                WindowEvent::FramebufferSize(w, h) if w > 0 && h > 0 => {
                    config.width = w as u32;
                    config.height = h as u32;
                    surface.configure(&device, &config);
                    storage_tex = create_storage_tex(config.width, config.height);
                    bind_group = make_bind_group(&storage_tex);
                }
                WindowEvent::CursorPos(x, y) => {
                    if let Some((lx, ly)) = last_cursor {
                        let dx = (x - lx) as f32;
                        let dy = (y - ly) as f32;

                        if looking {
                            yaw -= dx * sensitivity;
                            pitch = (pitch - dy * sensitivity).clamp(-1.55, 1.55); // ~ +/- 89 degrees
                        }
                    }
                    last_cursor = Some((x, y));

                    imgui.io_mut().add_mouse_pos_event([x as f32, y as f32]);
                }
                WindowEvent::MouseButton(btn, action, _) => {
                    let pressed = action == Action::Press;

                    if btn == glfw::MouseButton::Button1 && !imgui.io().want_capture_mouse && pressed {
                        looking = true;
                        window.set_cursor_mode(glfw::CursorMode::Disabled);
                    }

                    let pressed = action == Action::Press;
                    let button = match btn {
                        glfw::MouseButton::Button1 => Some(imgui::MouseButton::Left),
                        glfw::MouseButton::Button2 => Some(imgui::MouseButton::Right),
                        glfw::MouseButton::Button3 => Some(imgui::MouseButton::Middle),
                        _ => None,
                    };
                    if let Some(b) = button {
                        imgui.io_mut().add_mouse_button_event(b, pressed);
                    }
                }
                WindowEvent::Scroll(x, y) => {
                    imgui.io_mut().add_mouse_wheel_event([x as f32, y as f32]);
                }
                WindowEvent::Char(c) => {
                    imgui.io_mut().add_input_character(c);
                }

                _ => {}
            }
        }

        let speed: f64 = 100.0;

        let speed_frame = (speed * delta) as f32;

        let forward = [-yaw.sin(), 0.0, -yaw.cos()];
        let right = [yaw.cos(), 0.0, -yaw.sin()];

        // Accumulate movement vector to normalize diagonal speed
        let mut move_dir = [0.0f32; 3];

        if window.get_key(Key::W) == Action::Press {
            move_dir[0] += forward[0];
            move_dir[2] += forward[2];
        }
        if window.get_key(Key::S) == Action::Press {
            move_dir[0] -= forward[0];
            move_dir[2] -= forward[2];
        }
        if window.get_key(Key::D) == Action::Press {
            move_dir[0] += right[0];
            move_dir[2] += right[2];
        }
        if window.get_key(Key::A) == Action::Press {
            move_dir[0] -= right[0];
            move_dir[2] -= right[2];
        }
        if window.get_key(Key::Space) == Action::Press {
            move_dir[1] += 1.0;
        }
        if window.get_key(Key::LeftShift) == Action::Press {
            move_dir[1] -= 1.0;
        }

        // Normalize if moving so diagonal movement isn't faster
        let len = (move_dir[0].powi(2) + move_dir[1].powi(2) + move_dir[2].powi(2)).sqrt();
        if len > 0.0 {
            cam_pos[0] += (move_dir[0] / len) * speed_frame;
            cam_pos[1] += (move_dir[1] / len) * speed_frame;
            cam_pos[2] += (move_dir[2] / len) * speed_frame;
        }

        // update voxels
        let t = start_time.elapsed().as_secs_f32();
        let size_usize = size as usize;

        for x in 0..size_usize {
            for z in 0..size_usize {
                // sine wave
                let fx = x as f32 * 0.03;
                let fz = z as f32 * 0.03;
                let wave = ((fx + t * 2.0).sin() + (fz + t * 1.5).cos()) * 0.25 + 0.5;
                let height = (wave * (size as f32 - 1.0)) as usize;

                // y
                let col_start = (x * size_usize * size_usize) + (z * size_usize);
                let column = &mut int_data[col_start..col_start + size_usize];

                // fill mem fast
                column[..=height].fill(1);
                column[height + 1..].fill(0);
            }
        }

        queue.write_buffer(&int_buffer, 0, bytemuck::cast_slice(&int_data));


        

        // next frame from swap
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => continue,
            wgpu::CurrentSurfaceTexture::Outdated => {
                surface.configure(&device, &config);
                continue;
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                panic!("Swapchain surface lost");
            }
        };

        let _view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        // update camera view matrix
        camera_data.inv_view = build_camera_matrix(cam_pos, yaw, pitch);
        queue.write_buffer(&camera_buffer, 0, bytemuck::cast_slice(&[camera_data]));

        // render encode
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Render Encoder"),
        });

        {
            let mut compute_pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Compute Pass"),
                timestamp_writes: None,
            });

            compute_pass.set_pipeline(&compute_pipeline);
            compute_pass.set_bind_group(0, &bind_group, &[]);
            compute_pass.dispatch_workgroups(
                config.width.div_ceil(8),
                config.height.div_ceil(8),
                1,
            );
        }

        // update imgui
        imgui.io_mut().update_delta_time(frame_duration);

        let (win_w, win_h) = window.get_size();
        imgui.io_mut().display_size = [win_w as f32, win_h as f32];
        imgui.io_mut().display_framebuffer_scale = [
            config.width as f32 / win_w.max(1) as f32,
            config.height as f32 / win_h.max(1) as f32,
        ];

        // build imgui ui stuff
        let ui = imgui.new_frame();
        ui.window("Controls")
            .size([260.0, 120.0], imgui::Condition::FirstUseEver)
            .build(|| {
                ui.text("Debug");
                ui.text(format!("FPS: {:.1}", ui.io().framerate));
            });

        let draw_data = imgui.render();

        // copy compute output to window frame texture
        encoder.copy_texture_to_texture(
            storage_tex.as_image_copy(),
            frame.texture.as_image_copy(),
            wgpu::Extent3d {
                width: config.width,
                height: config.height,
                depth_or_array_layers: 1,
            },
        );

        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        {
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ImGui Overlay Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });

            imgui_renderer
                .render(draw_data, &queue, &device, &mut render_pass)
                .unwrap();
        }

        queue.submit(std::iter::once(encoder.finish()));
        frame.present();

        // Blocks the CPU just until the GPU finishes this frame's work
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
    }
}
