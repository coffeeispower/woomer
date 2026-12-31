use std::{env, ffi::c_void, process};

use libwayshot::WayshotConnection;
use raylib::{
    ffi::{Image as FfiImage, SetWindowMonitor, ToggleFullscreen},
    prelude::*,
};
const SPOTLIGHT_TINT: Color = Color::new(0x00, 0x00, 0x00, 190);

#[link(name = "glfw")]
extern "C" {
    fn glfwGetFramebufferSize(window: *mut c_void, width: *mut i32, height: *mut i32);
    fn glfwGetWindowSize(window: *mut c_void, width: *mut i32, height: *mut i32);
}

/// Physical framebuffer size and logical window size of the raylib window.
///
/// On Wayland with fractional/HiDPI scaling, the GL framebuffer is sized in
/// physical pixels while the window and pointer coordinates use logical pixels.
struct Viewport {
    framebuffer_width: i32,
    framebuffer_height: i32,
    window_width: i32,
    window_height: i32,
}

impl Viewport {
    fn query(window_handle: *mut c_void) -> Self {
        let (mut framebuffer_width, mut framebuffer_height) = (0, 0);
        let (mut window_width, mut window_height) = (0, 0);
        unsafe {
            glfwGetFramebufferSize(
                window_handle,
                &mut framebuffer_width,
                &mut framebuffer_height,
            );
            glfwGetWindowSize(window_handle, &mut window_width, &mut window_height);
        }
        Self {
            framebuffer_width,
            framebuffer_height,
            window_width,
            window_height,
        }
    }

    fn scale_x(&self) -> f32 {
        if self.window_width > 0 {
            self.framebuffer_width as f32 / self.window_width as f32
        } else {
            1.0
        }
    }

    fn scale_y(&self) -> f32 {
        if self.window_height > 0 {
            self.framebuffer_height as f32 / self.window_height as f32
        } else {
            1.0
        }
    }

    /// Converts a position from raylib's logical window coordinates into the
    /// physical framebuffer coordinates used by OpenGL (and gl_FragCoord).
    fn to_framebuffer(&self, point: Vector2) -> Vector2 {
        Vector2::new(point.x * self.scale_x(), point.y * self.scale_y())
    }

    /// raylib does not enable FLAG_WINDOW_HIGHDPI by default on Wayland, so its
    /// viewport and orthographic projection are sized from the logical window
    /// size. Drive both from the real framebuffer size instead.
    fn apply(&self) {
        unsafe {
            raylib::ffi::rlViewport(0, 0, self.framebuffer_width, self.framebuffer_height);
            raylib::ffi::rlMatrixMode(raylib::ffi::RL_PROJECTION as i32);
            raylib::ffi::rlLoadIdentity();
            raylib::ffi::rlOrtho(
                0.0,
                self.framebuffer_width as f64,
                self.framebuffer_height as f64,
                0.0,
                0.0,
                1.0,
            );
            raylib::ffi::rlMatrixMode(raylib::ffi::RL_MODELVIEW as i32);
            raylib::ffi::rlLoadIdentity();
        }
    }

    fn width_f(&self) -> f32 {
        self.framebuffer_width as f32
    }

    fn height_f(&self) -> f32 {
        self.framebuffer_height as f32
    }
}

fn output_scale(logical_height: u32, physical_height: u32) -> f32 {
    if logical_height > 0 {
        physical_height as f32 / logical_height as f32
    } else {
        1.0
    }
}

fn main() {
    let mut args = env::args();
    let bin = args.next().unwrap();

    // Define options
    let mut monitor_name: Option<String> = None;
    let mut output: Option<String> = None;
    let mut radius_multiplier: f32 = 1.0;
    let mut show_cursor = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--monitor" => {
                monitor_name = args.next().or_else(|| {
                    eprintln!("--monitor needs a value");
                    process::exit(1);
                })
            }
            "--output" => {
                output = args.next().or_else(|| {
                    eprintln!("--output needs a value");
                    process::exit(1);
                })
            }
            "--radius" => {
                let radius_str = args.next().unwrap_or_else(|| {
                    eprintln!("--radius needs a value");
                    process::exit(1);
                });

                radius_multiplier = radius_str.parse::<f32>().unwrap_or_else(|_| {
                    eprintln!("--radius must be a valid number (e.g., 5 or 3.5)");
                    process::exit(1);
                });
            }
            "--show-cursor" | "-S" => {
                show_cursor = true;
            }
            _other => print_help_and_exit(&bin),
        }
    }

    let wayshot_connection = WayshotConnection::new().expect("Failed to connect to wayshot");
    let outputs = wayshot_connection.get_all_outputs();

    if outputs.is_empty() {
        eprintln!("No Wayland outputs found.");
        process::exit(1);
    }

    let display_output = match monitor_name {
        None => &outputs[0],
        Some(ref name) => outputs
            .iter()
            .find(|out| &out.name == name)
            .unwrap_or_else(|| {
                eprintln!("Monitor '{}' not found.", name);
                process::exit(1);
            }),
    };

    let selected_output =
        match output {
            None => None,
            Some(ref name) => Some(outputs.iter().find(|out| &out.name == name).unwrap_or_else(
                || {
                    eprintln!("Output '{}' not found.", name);
                    process::exit(1);
                },
            )),
        };

    let screenshot_image = if let Some(output) = selected_output {
        wayshot_connection
            .screenshot_single_output(output, show_cursor)
            .expect("failed to take a screenshot")
            .to_rgba8()
    } else {
        wayshot_connection
            .screenshot_all(show_cursor)
            .expect("failed to take a screenshot")
            .to_rgba8()
    };

    let (width, height) = screenshot_image.dimensions();
    let screenshot_image = unsafe {
        Image::from_raw(FfiImage {
            // We can leak memory here because raylib will free the memory for us
            data: Box::new(screenshot_image.into_vec())
                .leak()
                .as_mut_ptr()
                .cast(),
            format: PixelFormat::PIXELFORMAT_UNCOMPRESSED_R8G8B8A8 as i32,
            mipmaps: 1,
            width: width as i32,
            height: height as i32,
        })
    };
    let (mut rl, thread) = raylib::init()
        .title(env!("CARGO_BIN_NAME"))
        .size(
            display_output
                .logical_region
                .inner
                .size
                .width
                .try_into()
                .unwrap(),
            display_output
                .logical_region
                .inner
                .size
                .height
                .try_into()
                .unwrap(),
        )
        .transparent()
        .undecorated()
        .vsync()
        .build();

    let idx = outputs
        .iter()
        .position(|o| o.name == display_output.name)
        .expect("Monitor not found");

    unsafe {
        ToggleFullscreen();
    }

    unsafe {
        SetWindowMonitor(idx as i32);
    }

    let window_handle = unsafe { rl.get_window_handle() };

    let screenshot_texture = rl
        .load_texture_from_image(&thread, &screenshot_image)
        .expect("failed to load screenshot into a texture");
    #[cfg(feature = "dev")]
    let mut spotlight_shader = rl
        .load_shader(&thread, None, Some("shaders/spotlight.fs"))
        .expect("Failed to load spotlight shader");

    #[cfg(not(feature = "dev"))]
    let mut spotlight_shader =
        rl.load_shader_from_memory(&thread, None, Some(include_str!("../shaders/spotlight.fs")));
    let display_scale = output_scale(
        display_output.logical_region.inner.size.height,
        display_output.physical_size.height,
    );
    let mut rl_camera = Camera2D::default();
    rl_camera.zoom = 1.0;
    rl_camera.target = Vector2::new(
        display_output.logical_region.inner.position.x as f32 * display_scale,
        display_output.logical_region.inner.position.y as f32 * display_scale,
    );

    let mut delta_scale = 0f64;
    let mut scale_pivot = Vector2::zero();
    let mut velocity = Vector2::default();
    let mut spotlight_radius_multiplier = 1.0;
    let mut spotlight_radius_multiplier_delta = 0.0;
    let mut mirror = false;
    #[cfg(feature = "dev")]
    let mut spotlight_tint_uniform_location;
    #[cfg(feature = "dev")]
    let mut cursor_position_uniform_location;
    #[cfg(feature = "dev")]
    let mut spotlight_radius_multiplier_uniform_location;
    #[cfg(not(feature = "dev"))]
    let spotlight_tint_uniform_location;
    #[cfg(not(feature = "dev"))]
    let cursor_position_uniform_location;
    #[cfg(not(feature = "dev"))]
    let spotlight_radius_multiplier_uniform_location;

    spotlight_tint_uniform_location = spotlight_shader.get_shader_location("spotlightTint");
    cursor_position_uniform_location = spotlight_shader.get_shader_location("cursorPosition");
    spotlight_radius_multiplier_uniform_location =
        spotlight_shader.get_shader_location("spotlightRadiusMultiplier");
    let mut should_exit = false;
    let mut enable_spotlight = false;
    while !rl.window_should_close() && !should_exit {
        // We check for A and Q due to differences between AZERTY and QWERTY keyboard layouts
        if rl.is_key_pressed(KeyboardKey::KEY_Q) || rl.is_key_pressed(KeyboardKey::KEY_A) {
            should_exit = true;
        }
        if rl.is_mouse_button_down(MouseButton::MOUSE_BUTTON_RIGHT) {
            break;
        }
        let viewport = Viewport::query(window_handle);
        let mouse_position = viewport.to_framebuffer(rl.get_mouse_position());
        let mouse_delta = viewport.to_framebuffer(rl.get_mouse_delta());
        #[cfg(feature = "dev")]
        if rl.is_key_pressed(KeyboardKey::KEY_R) {
            spotlight_shader = rl
                .load_shader(&thread, None, Some("shaders/spotlight.fs"))
                .expect("Failed to load spotlight shader");
            spotlight_tint_uniform_location = spotlight_shader.get_shader_location("spotlightTint");
            cursor_position_uniform_location =
                spotlight_shader.get_shader_location("cursorPosition");
            spotlight_radius_multiplier_uniform_location =
                spotlight_shader.get_shader_location("spotlightRadiusMultiplier");
        }
        if rl.is_key_pressed(KeyboardKey::KEY_LEFT_CONTROL)
            || rl.is_key_pressed(KeyboardKey::KEY_RIGHT_CONTROL)
        {
            spotlight_radius_multiplier = radius_multiplier * 3.0;
            spotlight_radius_multiplier_delta = -15.0;
        }
        if rl.is_key_pressed(KeyboardKey::KEY_F) {
            enable_spotlight = !enable_spotlight;
        }
        let scrolled_amount = rl.get_mouse_wheel_move_v().y;
        if scrolled_amount != 0.0 {
            match (
                enable_spotlight,
                rl.is_key_down(KeyboardKey::KEY_LEFT_SHIFT)
                    || rl.is_key_down(KeyboardKey::KEY_RIGHT_SHIFT),
            ) {
                (_, false) => {
                    delta_scale += scrolled_amount as f64;
                }
                (true, true) => {
                    spotlight_radius_multiplier_delta +=
                        (scrolled_amount * spotlight_radius_multiplier / 2.0) as f64;
                }
                _ => {}
            }
            scale_pivot = mouse_position;
        }
        if delta_scale.abs() > 0.5 {
            let p0 = scale_pivot / rl_camera.zoom;
            rl_camera.zoom = (rl_camera.zoom as f64 + delta_scale * rl.get_frame_time() as f64)
                .clamp(0.01, 100000.) as f32;
            let p1 = scale_pivot / rl_camera.zoom;
            rl_camera.target += p0 - p1;
            delta_scale -= delta_scale * rl.get_frame_time() as f64 * 4.0
        }
        spotlight_radius_multiplier = (spotlight_radius_multiplier as f64
            + spotlight_radius_multiplier_delta * rl.get_frame_time() as f64)
            .clamp(0.3, 10.) as f32;
        spotlight_radius_multiplier_delta -=
            spotlight_radius_multiplier_delta * rl.get_frame_time() as f64 * 8.0;
        const VELOCITY_THRESHOLD: f32 = 15.0;
        if rl.is_mouse_button_down(MouseButton::MOUSE_BUTTON_LEFT) {
            let delta = rl.get_screen_to_world2D(mouse_position - mouse_delta, rl_camera)
                - rl.get_screen_to_world2D(mouse_position, rl_camera);
            rl_camera.target += delta;
            velocity = delta * rl.get_fps().as_f32();
        } else if velocity.length_sqr() > VELOCITY_THRESHOLD * VELOCITY_THRESHOLD {
            rl_camera.target += velocity * rl.get_frame_time();
            velocity -= velocity * rl.get_frame_time() * 6.0 * rl_camera.zoom.clamp(0.6, 10.);
        }
        if rl.is_key_pressed(KeyboardKey::KEY_ZERO) {
            rl_camera.zoom = 1.0;
            rl_camera.target = selected_output.map_or(Vector2::zero(), |o| {
                let scale = output_scale(
                    o.logical_region.inner.size.height,
                    o.physical_size.height,
                );
                Vector2::new(
                    o.logical_region.inner.position.x as f32 * scale,
                    o.logical_region.inner.position.y as f32 * scale,
                )
            });
            mirror = false;
        }

        if rl.is_key_pressed(KeyboardKey::KEY_M) {
            mirror = !mirror;
        }

        let mut d = rl.begin_drawing(&thread);
        viewport.apply();
        let mut mode2d = d.begin_mode2D(rl_camera);
        let texture_width = width as f32;
        let texture_height = height as f32;
        let framebuffer_width = viewport.width_f();
        let framebuffer_height = viewport.height_f();
        if enable_spotlight {
            mode2d.clear_background(SPOTLIGHT_TINT);
            let mouse_position = viewport.to_framebuffer(mode2d.get_mouse_position());
            spotlight_shader.set_shader_value(
                spotlight_tint_uniform_location,
                SPOTLIGHT_TINT.color_normalize(),
            );
            let screen_height = viewport.height_f();
            spotlight_shader.set_shader_value(
                cursor_position_uniform_location,
                Vector2::new(mouse_position.x, screen_height - mouse_position.y),
            );
            spotlight_shader.set_shader_value(
                spotlight_radius_multiplier_uniform_location,
                spotlight_radius_multiplier * rl_camera.zoom,
            );

            let mut shader_mode = mode2d.begin_shader_mode(&mut spotlight_shader);
            shader_mode.draw_texture_pro(
                &screenshot_texture,
                Rectangle::new(0.0, 0.0, texture_width, texture_height),
                Rectangle::new(0.0, 0.0, framebuffer_width, framebuffer_height),
                Vector2::new(0.0, 0.0),
                0.0,
                Color::WHITE,
            );
        } else {
            mode2d.clear_background(Color::get_color(0));
            mode2d.draw_texture_pro(
                &screenshot_texture,
                Rectangle::new(
                    0.0,
                    0.0,
                    if mirror {
                        -texture_width
                    } else {
                        texture_width
                    },
                    texture_height,
                ),
                Rectangle::new(0.0, 0.0, framebuffer_width, framebuffer_height),
                Vector2::new(0.0, 0.0),
                0.0,
                Color::WHITE,
            );
        }
    }
}

fn print_help_and_exit(bin: &str) -> ! {
    eprintln!(
        "\
{bin}  – Wayland screen-zoom tool

USAGE:
    {bin} [OPTIONS]

OPTIONS:
    --monitor <name>     Monitor that the window will be shown on. Defaults to primary if not specified
    --output <name>      Monitor that should be captured. Captures all monitors if not specified
    --radius <integer>   Size of the vignette radius. Bigger number means bigger radius. Defaults to 1
    -S --show-cursor     Whether to show cursor. Defaults to false, specify to enable",
        bin = bin
    );
    process::exit(0);
}
