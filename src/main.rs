use std::{env, process};

use libwayshot::WayshotConnection;
use raylib::{
    ffi::{Image as FfiImage, SetWindowMonitor, ToggleFullscreen},
    prelude::*,
};
const SPOTLIGHT_TINT: Color = Color::new(0x00, 0x00, 0x00, 190);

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
    let mut rl_camera = Camera2D::default();
    rl_camera.zoom = 1.0;
    rl_camera.target = Vector2::new(
        display_output.logical_region.inner.position.x as f32,
        display_output.logical_region.inner.position.y as f32,
    );

    let mut delta_scale = 0f64;
    let mut scale_pivot = rl.get_mouse_position();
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
            scale_pivot = rl.get_mouse_position();
        }
        if delta_scale.abs() > 0.5 {
            let zoom_scalar_vec = |c: &Camera2D| Vector2::new(c.zoom, c.zoom);
            let p0 = scale_pivot / zoom_scalar_vec(&rl_camera);
            rl_camera.zoom = (rl_camera.zoom as f64 + delta_scale * rl.get_frame_time() as f64)
                .clamp(0.01, 100000.) as f32;
            let p1 = scale_pivot / zoom_scalar_vec(&rl_camera);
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
            let delta = rl
                .get_screen_to_world2D(rl.get_mouse_position() - rl.get_mouse_delta(), rl_camera)
                - rl.get_screen_to_world2D(rl.get_mouse_position(), rl_camera);
            rl_camera.target += delta;
            velocity = delta * rl.get_fps().as_f32();
        } else if velocity.length_sqr() > VELOCITY_THRESHOLD * VELOCITY_THRESHOLD {
            rl_camera.target += velocity * rl.get_frame_time();
            velocity -= velocity * rl.get_frame_time() * 6.0 * rl_camera.zoom.clamp(0.6, 10.);
        }
        if rl.is_key_pressed(KeyboardKey::KEY_ZERO) {
            rl_camera.zoom = 1.0;
            rl_camera.target = Vector2::new(
                selected_output.map_or(0.0, |o| o.logical_region.inner.position.x as f32),
                selected_output.map_or(0.0, |o| o.logical_region.inner.position.y as f32),
            );
            mirror = false;
        }

        if rl.is_key_pressed(KeyboardKey::KEY_M) {
            mirror = !mirror;
        }

        let mut d = rl.begin_drawing(&thread);
        let mut mode2d = d.begin_mode2D(rl_camera);
        if enable_spotlight {
            mode2d.clear_background(SPOTLIGHT_TINT);
            let mouse_position = mode2d.get_mouse_position();
            spotlight_shader.set_shader_value(
                spotlight_tint_uniform_location,
                SPOTLIGHT_TINT.color_normalize(),
            );
            let screen_height = mode2d.get_screen_height().as_f32();
            spotlight_shader.set_shader_value(
                cursor_position_uniform_location,
                Vector2::new(mouse_position.x, screen_height - mouse_position.y),
            );
            spotlight_shader.set_shader_value(
                spotlight_radius_multiplier_uniform_location,
                spotlight_radius_multiplier * rl_camera.zoom,
            );

            let mut shader_mode = mode2d.begin_shader_mode(&mut spotlight_shader);
            shader_mode.draw_texture(&screenshot_texture, 0, 0, Color::WHITE);
        } else {
            mode2d.clear_background(Color::get_color(0));
            let scr_w = mode2d.get_screen_width().as_f32();
            let scr_h = mode2d.get_screen_height().as_f32();
            mode2d.draw_texture_pro(
                &screenshot_texture,
                Rectangle::new(0.0, 0.0, if mirror { -scr_w } else { scr_w }, scr_h),
                Rectangle::new(0.0, 0.0, scr_w, scr_h),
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
