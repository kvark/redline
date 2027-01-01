const GHOST_CYAN: egui::Color32 = egui::Color32::from_rgb(110, 220, 255);
const CHAMP_GOLD: egui::Color32 = egui::Color32::from_rgb(255, 205, 90);

impl Game {
    pub fn on_event(
        &mut self,
        event: &winit::event::WindowEvent,
    ) -> Result<winit::event_loop::ControlFlow, QuitEvent> {
        // Escape must win over egui focus (selectables mark the event consumed).
        if let winit::event::WindowEvent::KeyboardInput {
            event:
                winit::event::KeyEvent {
                    physical_key: winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Escape),
                    state: winit::event::ElementState::Pressed,
                    ..
                },
            ..
        } = *event
        {
            #[cfg(not(target_arch = "wasm32"))]
            if self.in_menu {
                return Err(QuitEvent);
            }
        }

        // Esc and Tab (also on the web, where the browser may reserve Esc for
        // fullscreen) toggle the race overlay on every platform.
        if let winit::event::WindowEvent::KeyboardInput {
            event:
                winit::event::KeyEvent {
                    physical_key:
                        winit::keyboard::PhysicalKey::Code(
                            winit::keyboard::KeyCode::Escape | winit::keyboard::KeyCode::Tab,
                        ),
                    state: winit::event::ElementState::Pressed,
                    repeat,
                    ..
                },
            ..
        } = *event
            && !self.in_menu
        {
            if !repeat {
                self.toggle_race_overlay();
                self.window.request_redraw();
            }
            return Ok(winit::event_loop::ControlFlow::Poll);
        }

        // Pause is global during a race, including when an egui widget has focus.
        if let winit::event::WindowEvent::KeyboardInput {
            event:
                winit::event::KeyEvent {
                    physical_key: winit::keyboard::PhysicalKey::Code(key),
                    state,
                    repeat,
                    ..
                },
            ..
        } = *event
            && !self.in_menu
            && control::pause_key_intent(key, state, repeat)
        {
            self.toggle_pause_control();
            self.window.request_redraw();
            return Ok(winit::event_loop::ControlFlow::Poll);
        }

        // Enter rematch from the results board (keep craft + circuit).
        if let winit::event::WindowEvent::KeyboardInput {
            event:
                winit::event::KeyEvent {
                    physical_key: winit::keyboard::PhysicalKey::Code(key),
                    state: winit::event::ElementState::Pressed,
                    ..
                },
            ..
        } = *event
            && matches!(
                key,
                winit::keyboard::KeyCode::Enter | winit::keyboard::KeyCode::NumpadEnter
            )
            && self.race_results.is_some()
        {
            self.rematch();
            self.window.request_redraw();
            return Ok(winit::event_loop::ControlFlow::Poll);
        }

        let response = self.egui_state.on_window_event(&self.window, event);
        if response.repaint {
            self.window.request_redraw();
        }
        if response.consumed {
            return Ok(winit::event_loop::ControlFlow::Poll);
        }

        match *event {
            winit::event::WindowEvent::KeyboardInput {
                event:
                    winit::event::KeyEvent {
                        physical_key: winit::keyboard::PhysicalKey::Code(key_code),
                        state,
                        ..
                    },
                ..
            } => {
                let pressed = state == winit::event::ElementState::Pressed;
                // Throttle/steer may be held through the lights; impulses wait for GO.
                let on_grid = !self.in_menu;
                let drive_ok = on_grid
                    && !self.countdown_locks_drive()
                    && self.race_results.is_none();
                match key_code {
                    winit::keyboard::KeyCode::ArrowUp | winit::keyboard::KeyCode::KeyW
                        if on_grid =>
                    {
                        self.throttle_forward = pressed;
                    }
                    winit::keyboard::KeyCode::ArrowDown | winit::keyboard::KeyCode::KeyS
                        if on_grid =>
                    {
                        self.throttle_reverse = pressed;
                    }
                    winit::keyboard::KeyCode::ArrowLeft | winit::keyboard::KeyCode::KeyA
                        if on_grid =>
                    {
                        self.steer_left = pressed;
                    }
                    winit::keyboard::KeyCode::ArrowRight | winit::keyboard::KeyCode::KeyD
                        if on_grid =>
                    {
                        self.steer_right = pressed;
                    }
                    winit::keyboard::KeyCode::KeyR if pressed && drive_ok => {
                        self.respawn();
                    }
                    winit::keyboard::KeyCode::Space if pressed && drive_ok => {
                        let pose = self.vehicle.pose(&self.engine);
                        let up = pose.position.normalize_or_zero();
                        self.engine.apply_linear_impulse(
                            self.vehicle.body_handle,
                            (self.vehicle.jump_impulse * up).into(),
                        );
                    }
                    winit::keyboard::KeyCode::Comma if pressed && drive_ok => {
                        let pose = self.vehicle.pose(&self.engine);
                        let forward = pose.orientation * glam::Vec3::Z;
                        self.engine.apply_angular_impulse(
                            self.vehicle.body_handle,
                            (self.vehicle.roll_impulse * forward).into(),
                        );
                    }
                    winit::keyboard::KeyCode::Period if pressed && drive_ok => {
                        let pose = self.vehicle.pose(&self.engine);
                        let forward = pose.orientation * glam::Vec3::Z;
                        self.engine.apply_angular_impulse(
                            self.vehicle.body_handle,
                            (-self.vehicle.roll_impulse * forward).into(),
                        );
                    }
                    _ => {}
                }
            }
            winit::event::WindowEvent::Focused(false) => {
                // Key-up events are not guaranteed when the player tabs away.
                self.throttle_forward = false;
                self.throttle_reverse = false;
                self.steer_left = false;
                self.steer_right = false;
            }
            winit::event::WindowEvent::CloseRequested => return Err(QuitEvent),
            winit::event::WindowEvent::Resized(_)
            | winit::event::WindowEvent::ScaleFactorChanged { .. } => {
                #[cfg(target_arch = "wasm32")]
                sync_web_canvas(&self.window);
            }
            winit::event::WindowEvent::RedrawRequested => {
                let wait = self.on_draw();
                if let Some(ref mut left) = self.smoke_frames_left {
                    *left = left.saturating_sub(1);
                    if *left == 0 {
                        log::info!("Smoke test finished");
                        return Err(QuitEvent);
                    }
                }
                if self.script_finished() {
                    log::info!(
                        "Drive script finished sim={:.1}s lap={} cp={} race_time={:.1} last_lap={:?} best_lap={:?} pad_hits={}/{} ai_pad_hits={:?}",
                        self.sim_time,
                        self.race.lap,
                        self.race.next_checkpoint,
                        self.race.time,
                        self.race.last_lap_time,
                        self.race.best_lap,
                        self.vehicle.pad_hits(),
                        self.boost_pads.len(),
                        self.ai_drivers
                            .iter()
                            .map(|driver| driver.vehicle.pad_hits())
                            .collect::<Vec<_>>()
                    );
                    log::info!("{}", self.race_stats_summary());
                    log::info!("{}", self.launch_summary());
                    log::info!("{}", self.frame_summary());
                    log::info!("{}", self.dust_ledger.summary("Edge dust"));
                    log::info!("{}", self.trail_ledger.summary("Wheel trail"));
                    log::info!("{}", self.audio_cues.summary());
                    if let Some(session) = self.ghost.as_ref() {
                        log::info!("{}", session.summary());
                    }
                    return Err(QuitEvent);
                }
                return Ok(if let Some(when) = time::Instant::now().checked_add(wait) {
                    winit::event_loop::ControlFlow::WaitUntil(when)
                } else {
                    winit::event_loop::ControlFlow::Wait
                });
            }
            _ => {}
        }

        Ok(winit::event_loop::ControlFlow::Poll)
    }

    fn toggle_race_overlay(&mut self) {
        match self.race_overlay.take() {
            Some(previously_paused) => {
                if self.is_paused != previously_paused {
                    self.toggle_pause();
                }
            }
            None => {
                self.race_overlay = Some(self.is_paused);
                if !self.is_paused {
                    self.toggle_pause();
                }
            }
        }
    }

    /// The pause button and P resume straight into the race from the overlay.
    fn toggle_pause_control(&mut self) {
        if self.race_overlay.is_some() && self.is_paused {
            self.race_overlay = None;
        }
        self.toggle_pause();
    }

    fn toggle_pause(&mut self) {
        self.is_paused = !self.is_paused;
        // Never include paused wall time in the next fixed-step update.
        self.last_physics_update = time::Instant::now();
    }

    fn respawn(&mut self) {
        self.chase.cut();
        self.vehicle.teleport(&mut self.engine, &self.spawn);
        self.vehicle.reset_boost_stats();
        self.race.reset();
        if let Some(session) = self.ghost.as_mut() {
            session.lapper.restart();
        } else {
            self.hud_lapper.restart();
        }
        self.lap_callout = None;
        self.callout_stack = Default::default();
        self.race_results = None;
        for driver in self.ai_drivers.iter_mut() {
            driver.race.reset();
        }
    }

    fn recover(&mut self) {
        let pose = self.vehicle.pose(&self.engine);
        let up = pose.position.normalize_or_zero();
        let fwd = project_tangent(pose.orientation * glam::Vec3::Z, up);
        let next = Isometry {
            position: pose.position + up * 2.0,
            orientation: planet::surface_quat(up, fwd),
        };
        self.vehicle.teleport(&mut self.engine, &next);
        self.chase.cut();
    }

    fn on_draw(&mut self) -> time::Duration {
        #[cfg(target_arch = "wasm32")]
        sync_web_canvas(&self.window);
        let frame_started = time::Instant::now();
        self.update_time();
        self.update_engine_audio();
        let sim_ms = frame_started.elapsed().as_secs_f32() * 1e3;

        let ui_started = time::Instant::now();
        let raw_input = self.egui_state.take_egui_input(&self.window);
        let egui_context = self.egui_state.egui_ctx().clone();
        let egui_output = egui_context.run_ui(raw_input, |egui_ctx| {
            if self.in_menu {
                self.populate_menu(egui_ctx);
            } else {
                self.populate_countdown(egui_ctx);
                self.populate_results(egui_ctx);
                // Explicit layers: lines on Background, callouts on Foreground.
                self.populate_speed_lines(egui_ctx);
                self.populate_callout_stack(egui_ctx);
                self.populate_race_hud(egui_ctx);
                if self.race_overlay.is_some() {
                    let ctx = egui_ctx.ctx().clone();
                    let max_h = (ctx.content_rect().height() - 80.0).max(120.0);
                    egui::Window::new("Race controls")
                        .order(egui::Order::Foreground)
                        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                        .collapsible(false)
                        .resizable(false)
                        .movable(false)
                        .default_width(360.0)
                        .show(&ctx, |ui| {
                            ui.ctx().move_to_top(ui.layer_id());
                            egui::ScrollArea::vertical()
                                .max_height(max_h)
                                .show(ui, |ui| {
                                    if ui.button("Close [Esc / Tab]").clicked() {
                                        self.toggle_race_overlay();
                                    }
                                    self.populate_hud(ui);
                                });
                        });
                }
            }
        });

        self.egui_state
            .handle_platform_output(&self.window, egui_output.platform_output);

        self.apply_feel();
        self.place_ghost();
        let camera = self.follow_camera();
        self.update_local_lights(glam::Vec3::from(camera.transform.position));
        let primitives = self
            .egui_state
            .egui_ctx()
            .tessellate(egui_output.shapes, egui_output.pixels_per_point);
        let ui_ms = ui_started.elapsed().as_secs_f32() * 1e3;
        let render_started = time::Instant::now();
        self.engine.render(
            &camera,
            &primitives,
            &egui_output.textures_delta,
            self.window.inner_size(),
            self.window.scale_factor() as f32,
        );
        if self.script.is_some() {
            self.frame_ms.push((
                frame_started.elapsed().as_secs_f32() * 1e3,
                render_started.elapsed().as_secs_f32() * 1e3,
            ));
        }
        if cfg!(debug_assertions) && self.frame_index.is_multiple_of(20) {
            log::debug!(
                "cpu frame sim={:.1}ms ui={:.1}ms render={:.1}ms total={:.1}ms",
                sim_ms,
                ui_ms,
                render_started.elapsed().as_secs_f32() * 1e3,
                frame_started.elapsed().as_secs_f32() * 1e3
            );
        }
        egui_output.viewport_output[&self.egui_viewport_id].repaint_delay
    }


    fn populate_speed_lines(&self, ui: &egui::Ui) {
        let (lin, _) = self.engine.get_velocity(self.vehicle.body_handle);
        let speed = glam::Vec3::from(lin).length();
        let surge = self.speed_surge;
        let intensity = speed_fx::line_intensity(speed, surge.level);
        let streaks = speed_fx::streaks(intensity, self.sim_time, surge.flash);
        if streaks.is_empty() {
            return;
        }
        let ctx = ui.ctx();
        // Behind every HUD area; egui still composites over the 3D frame.
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::new("speed_lines"),
        ));
        let rect = ctx.content_rect();
        // Focus a little above center: the chase camera looks over the craft.
        let focus = egui::pos2(rect.center().x, rect.top() + rect.height() * 0.46);
        let reach = (rect.width().powi(2) + rect.height().powi(2)).sqrt() * 0.5;
        let scale = rect.height() / 720.0;
        let [r, g, b] = speed_fx::line_color(surge.level);
        let mut mesh = egui::Mesh::default();
        // Tunnel vignette: an ellipse hugging all four screen edges, clear
        // through the middle, dusk-dark at the rim.
        let radii = rect.size() * 0.5;
        let dark = (speed_fx::vignette(intensity) * 255.0) as u8;
        let rim = egui::Color32::from_rgba_unmultiplied(8, 4, 16, dark);
        let shoulder = egui::Color32::from_rgba_unmultiplied(8, 4, 16, dark * 2 / 5);
        push_ring(
            &mut mesh,
            focus,
            radii,
            &[
                (0.5, egui::Color32::TRANSPARENT),
                (0.78, shoulder),
                (1.15, rim),
            ],
        );
        // Boost flash: a thin, faint cyan rim right at the screen edge
        // (only ever from boost), strongest on the onset flash.
        let glow = (surge.flash * 150.0 + surge.level * 45.0).min(185.0) as u8;
        if glow > 0 {
            let cyan = egui::Color32::from_rgba_unmultiplied(70, 224, 255, glow);
            push_ring(
                &mut mesh,
                focus,
                radii,
                &[(0.93, egui::Color32::TRANSPARENT), (1.12, cyan)],
            );
        }
        // Tapered streaks: a sliver at the inner tip, widest at the outer end.
        for streak in streaks.as_slice() {
            let dir = egui::vec2(streak.angle.cos(), streak.angle.sin());
            let side = egui::vec2(-dir.y, dir.x) * (streak.width * scale * 0.5);
            let p0 = focus + dir * (streak.inner * reach);
            let p1 = focus + dir * (streak.outer * reach);
            let alpha = (streak.alpha * 255.0) as u8;
            let tip = egui::Color32::from_rgba_unmultiplied(r, g, b, alpha / 5);
            let tail = egui::Color32::from_rgba_unmultiplied(r, g, b, alpha);
            let base = mesh.vertices.len() as u32;
            mesh.colored_vertex(p0, tip);
            mesh.colored_vertex(p1 + side, tail);
            mesh.colored_vertex(p1 - side, tail);
            mesh.add_triangle(base, base + 1, base + 2);
        }
        painter.add(egui::Shape::mesh(mesh));
    }

    fn countdown_locks_drive(&self) -> bool {
        self.start_countdown
            .as_ref()
            .is_some_and(|c| c.controls_locked())
    }

    fn populate_countdown(&self, ui: &egui::Ui) {
        let Some(label) = self
            .start_countdown
            .as_ref()
            .and_then(|c| c.label())
        else {
            return;
        };
        let go = label == "GO";
        let color = if go {
            egui::Color32::from_rgb(120, 255, 140)
        } else {
            egui::Color32::from_rgb(255, 220, 90)
        };
        egui::Area::new(egui::Id::new("start_countdown"))
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 140.0))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                ui.vertical_centered(|ui| {
                    // Hint sits above the numeral, over the sky, clear of the craft.
                    let hint = if go { " " } else { "Throttle on GO to launch · too early bogs" };
                    ui.label(
                        egui::RichText::new(hint)
                            .size(20.0)
                            .strong()
                            .color(egui::Color32::from_rgba_unmultiplied(240, 240, 240, 220)),
                    );
                    ui.label(
                        egui::RichText::new(label)
                            .size(128.0)
                            .strong()
                            .color(color),
                    );
                });
            });
    }

    fn sync_callout_stack(&mut self) {
        use crate::callout_stack::{Callout, Id};

        let launch = self
            .launch
            .as_ref()
            .and_then(|s| s.banner())
            .map(|rating| Callout::new(Id::Launch(rating)));

        let pad = self.vehicle.pad_boost_intensity().max(self.launch_thrust());
        let rejoin = self.vehicle.ribbon_boost_intensity();
        let level = pad.max(rejoin);
        let boost = (level > 0.01).then(|| Callout {
            boost_level: level,
            pad: pad >= rejoin,
            ..Callout::new(Id::Boost)
        });

        // Don't fight the start lights for screen center.
        let lap = if self.start_countdown.is_none() {
            self.lap_callout.as_ref().map(|banner| Callout {
                age: banner.age(),
                finish_time: if banner.kind() == lap_callout::CalloutKind::Finish {
                    self.race.last_lap_time
                } else {
                    None
                },
                ..Callout::new(Id::Lap(banner.kind()))
            })
        } else {
            None
        };
        self.callout_stack
            .sync(self.sim_time, [launch, boost, lap]);
    }

    fn populate_callout_stack(&self, ui: &egui::Ui) {
        use crate::callout_stack::{Callout, GAP, Id, TOP};

        let ctx = ui.ctx();
        let rect = ctx.content_rect();
        let mut top = if rect.height() >= 400.0 { TOP } else { 12.0 };

        for slot in 0..2 {
            let current = self.callout_stack.slots[slot].map(|entry| entry.callout);
            let fading = self.callout_stack.fading(slot, self.sim_time);
            if current.is_none() && fading.is_none() {
                continue;
            }

            let draw = |callout: Callout, fading: bool, opacity: f32| -> f32 {
                let (title, subtitle, color, size) = match callout.id {
                    Id::Boost => {
                        let level = callout.boost_level;
                        let alpha = (170.0 + 85.0 * level) as u8;
                        let color = if callout.pad {
                            egui::Color32::from_rgba_unmultiplied(90, 230, 255, alpha)
                        } else {
                            egui::Color32::from_rgba_unmultiplied(255, 170, 70, alpha)
                        };
                        ("» BOOST «", None, color, 30.0 + 10.0 * level)
                    }
                    Id::Launch(rating) => {
                        let color = match rating {
                            launch::Rating::Perfect => egui::Color32::from_rgb(90, 230, 255),
                            launch::Rating::Good => egui::Color32::from_rgb(120, 255, 140),
                            launch::Rating::Jump => egui::Color32::from_rgb(255, 90, 90),
                            launch::Rating::Late => egui::Color32::from_rgb(220, 200, 160),
                        };
                        (rating.label(), None, color, 36.0)
                    }
                    Id::Lap(kind) => match kind {
                        lap_callout::CalloutKind::LapComplete { lap_time } => (
                            "LAP",
                            Some(format_time(lap_time)),
                            egui::Color32::from_rgb(120, 220, 255),
                            64.0,
                        ),
                        lap_callout::CalloutKind::FinalLap { previous_lap } => (
                            "FINAL LAP",
                            Some(format_time(previous_lap)),
                            egui::Color32::from_rgb(255, 90, 90),
                            72.0,
                        ),
                        lap_callout::CalloutKind::Finish => (
                            "FINISH",
                            callout.finish_time.map(format_time),
                            egui::Color32::from_rgb(120, 255, 140),
                            64.0,
                        ),
                        lap_callout::CalloutKind::SectorBest { sector_time } => (
                            "BEST SECTOR",
                            Some(format_time(sector_time)),
                            egui::Color32::from_rgb(200, 120, 255),
                            42.0,
                        ),
                    },
                };

                let sub_color = egui::Color32::from_rgba_unmultiplied(240, 240, 240, 220);
                let spacing = ctx.global_style().spacing.item_spacing.y;
                let height = ctx.fonts_mut(|fonts| {
                    let title_height = fonts
                        .layout_no_wrap(title.to_owned(), egui::FontId::proportional(size), color)
                        .size()
                        .y;
                    let subtitle_height = subtitle.as_ref().map_or(0.0, |sub| {
                        spacing
                            + fonts
                                .layout_no_wrap(
                                    sub.clone(),
                                    egui::FontId::proportional(28.0),
                                    sub_color,
                                )
                                .size()
                                .y
                    });
                    title_height + subtitle_height
                });

                egui::Area::new(egui::Id::new(("callout_stack", slot, fading)))
                    .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, top))
                    .order(egui::Order::Foreground)
                    .interactable(false)
                    .show(ctx, |ui| {
                        if opacity < 1.0 {
                            ui.multiply_opacity(opacity);
                        }
                        let content = |ui: &mut egui::Ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(title).size(size).strong().color(color),
                                )
                                .wrap_mode(egui::TextWrapMode::Extend),
                            );
                            if let Some(sub) = subtitle.as_deref() {
                                ui.label(
                                    egui::RichText::new(sub)
                                        .size(28.0)
                                        .color(sub_color),
                                );
                            }
                        };
                        if matches!(callout.id, Id::Lap(_)) {
                            ui.vertical_centered(|ui| content(ui));
                        } else {
                            content(ui);
                        }
                    });
                height
            };

            let mut height: f32 = 0.0;
            if let Some((old, opacity)) = fading {
                height = height.max(draw(old, true, opacity));
            }
            if let Some(callout) = current {
                let opacity = fading.map_or(1.0, |(_, old)| 1.0 - old);
                height = height.max(draw(callout, false, opacity));
            }
            top += height + GAP;
        }
    }

    fn populate_results(&mut self, ui: &egui::Ui) {
        let Some(board) = self.race_results.as_ref() else {
            return;
        };
        if self.start_countdown.is_some() || self.lap_callout.is_some() {
            return;
        }
        let place = board.place;
        let field = board.field;
        let race_time = board.race_time;
        let best_lap = board.best_lap;
        let last_lap = board.last_lap;
        let launch = board.launch;
        let margin = board.margin();
        let new_ghost = self.ghost.as_ref().is_some_and(|g| g.saved);
        let rows: Vec<(String, String, bool)> = board
            .standings
            .iter()
            .enumerate()
            .map(|(i, row)| {
                (
                    format!("P{}  {}", i + 1, row.name()),
                    row.gap_text(i + 1),
                    row.racer == 0,
                )
            })
            .collect();
        let champ = self.champ_mode.then(|| {
            let table = &self.championship.table;
            let rows: Vec<(String, String, String, bool)> = table
                .table()
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    let won = self.championship.last.iter().find(|l| l.0 == e.racer);
                    (
                        format!("{}  {}", i + 1, championship::name(e.racer)),
                        won.map_or(String::new(), |l| format!("+{}", l.1)),
                        format!("{} pts", e.points),
                        e.racer == 0,
                    )
                })
                .collect();
            (table.races, table.champion(), rows)
        });
        let rematch_label = match champ {
            Some((_, Some(_), _)) => "New Championship".to_string(),
            Some((races, None, _)) => format!("Next Race {}/{}", races + 1, championship::RACES),
            None => "Rematch".to_string(),
        };
        let mut rematch_clicked = false;
        let mut continue_clicked = false;
        egui::Area::new(egui::Id::new("race_results"))
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, -24.0))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(&ui.ctx().global_style())
                    .inner_margin(egui::Margin::symmetric(28, 20))
                    .show(ui, |ui| {
                        ui.set_min_width(280.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new("RESULTS")
                                    .size(28.0)
                                    .strong()
                                    .color(egui::Color32::from_rgb(120, 220, 255)),
                            );
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new(format!("P{place} / {field}"))
                                    .size(64.0)
                                    .strong()
                                    .color(egui::Color32::from_rgb(120, 255, 140)),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(format!("Race  {}", format_time(race_time)))
                                    .size(22.0)
                                    .color(egui::Color32::from_rgba_unmultiplied(240, 240, 240, 230)),
                            );
                            if let Some(best) = best_lap {
                                ui.label(format!("Best lap  {}", format_time(best)));
                            }
                            if let Some(last) = last_lap {
                                ui.label(format!("Last lap  {}", format_time(last)));
                            }
                            if let Some(m) = margin {
                                ui.label(format!("{} {}", m.text(), m.reference()));
                            }
                            if let Some(rating) = launch {
                                ui.label(format!("Launch  {}", rating.label()));
                            }
                            if new_ghost {
                                ui.colored_label(GHOST_CYAN, "New ghost saved: race it next");
                            }
                            if !rows.is_empty() {
                                ui.add_space(8.0);
                                egui::Grid::new("standings").num_columns(2).spacing([28.0, 2.0]).show(
                                    ui,
                                    |ui| {
                                        for row in &rows {
                                            let color = if row.2 {
                                                egui::Color32::from_rgb(120, 255, 140)
                                            } else {
                                                egui::Color32::from_rgb(220, 220, 220)
                                            };
                                            ui.colored_label(color, &row.0);
                                            ui.colored_label(color, &row.1);
                                            ui.end_row();
                                        }
                                    },
                                );
                            }
                            if let Some(&(races, champion, ref rows)) = champ.as_ref() {
                                ui.add_space(10.0);
                                let title = format!(
                                    "CHAMPIONSHIP  ·  RACE {races} OF {}",
                                    championship::RACES
                                );
                                ui.label(egui::RichText::new(title).size(18.0).strong().color(CHAMP_GOLD));
                                egui::Grid::new("championship").num_columns(3).spacing([24.0, 2.0]).show(
                                    ui,
                                    |ui| {
                                        for row in rows {
                                            let color = if row.3 { CHAMP_GOLD } else { egui::Color32::from_rgb(220, 220, 220) };
                                            ui.colored_label(color, &row.0);
                                            ui.colored_label(color, &row.1);
                                            ui.colored_label(color, &row.2);
                                            ui.end_row();
                                        }
                                    },
                                );
                                if let Some(racer) = champion {
                                    let text = format!("CHAMPION: {}", championship::name(racer));
                                    ui.label(egui::RichText::new(text).size(26.0).strong().color(CHAMP_GOLD));
                                    ui.label("Championship complete");
                                }
                            }
                            ui.add_space(14.0);
                            ui.horizontal(|ui| {
                                if ui
                                    .add_sized([150.0, 32.0], egui::Button::new(&rematch_label))
                                    .clicked()
                                {
                                    rematch_clicked = true;
                                }
                                if ui
                                    .add_sized([150.0, 32.0], egui::Button::new("Continue"))
                                    .clicked()
                                {
                                    continue_clicked = true;
                                }
                            });
                            ui.label(
                                egui::RichText::new(format!("Enter {} · Esc menu · auto-return", rematch_label.to_lowercase()))
                                    .size(14.0)
                                    .color(egui::Color32::from_rgba_unmultiplied(200, 200, 200, 160)),
                            );
                        });
                    });
            });
        if rematch_clicked {
            // Same craft + circuit; start_race clears results and restarts lights.
            self.rematch();
        } else if continue_clicked {
            self.race_results = None;
            self.open_menu();
        }
    }

    fn populate_menu(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show_inside(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(48.0);
                ui.heading("REDLINE");
                ui.label("Futuristic planet-circuit racing. Physics-first. Mars is home.");
                ui.add_space(16.0);

                ui.group(|ui| {
                    ui.set_min_width(360.0);
                    ui.label(egui::RichText::new("Craft").strong());
                    for id in menu::VehicleId::ALL {
                        ui.selectable_value(&mut self.menu_vehicle, id, id.label());
                    }
                    ui.add_space(4.0);
                    ui.label(self.menu_vehicle.blurb());
                });

                ui.add_space(12.0);

                ui.group(|ui| {
                    ui.set_min_width(360.0);
                    ui.label(egui::RichText::new("Circuit").strong());
                    for id in menu::MapId::ALL {
                        ui.selectable_value(&mut self.menu_map, id, id.label());
                    }
                    ui.add_space(4.0);
                    ui.label(self.menu_map.blurb());
                    let circuit = self.menu_map.key();
                    if let Some(session) = self.ghost.as_mut()
                        && let Some(lap) = session.stored(circuit)
                    {
                        ui.add_space(6.0);
                        let text = format!("Best-lap ghost  {}", format_time(lap));
                        ui.colored_label(GHOST_CYAN, text);
                        if ui.button("Clear Ghost").clicked() {
                            session.clear(circuit);
                        }
                    }
                });

                ui.add_space(12.0);
                let mut start_champ = false;
                ui.group(|ui| {
                    ui.set_min_width(360.0);
                    ui.label(egui::RichText::new("Championship").strong());
                    let champ = &self.championship;
                    ui.label(format!(
                        "{} races on {} · points 10-6-4-3",
                        championship::RACES,
                        menu::MapId::MarsClassic.label()
                    ));
                    let standings: Vec<String> = champ
                        .table
                        .table()
                        .iter()
                        .map(|e| format!("{} {}", championship::name(e.racer), e.points))
                        .collect();
                    if !standings.is_empty() {
                        ui.colored_label(CHAMP_GOLD, standings.join("  ·  "));
                    }
                    let label = if let Some(racer) = champ.table.champion() {
                        ui.label(format!("Complete: {} won", championship::name(racer)));
                        "New Championship".to_string()
                    } else if champ.in_progress() {
                        format!("Resume Championship: race {} of {}", champ.race_number(), championship::RACES)
                    } else {
                        "Start Championship".to_string()
                    };
                    let has_points = champ.table.races > 0;
                    if ui.add_sized([300.0, 32.0], egui::Button::new(label)).clicked() {
                        start_champ = true;
                    }
                    if has_points && ui.button("Reset Championship").clicked() {
                        self.championship.reset();
                    }
                });
                if start_champ {
                    self.start_championship();
                }

                ui.add_space(20.0);
                if ui
                    .add_sized([220.0, 36.0], egui::Button::new("Enter Circuit"))
                    .clicked()
                {
                    self.champ_mode = false;
                    self.start_race();
                }

                ui.add_space(24.0);
                ui.label("Esc quit   ·   Menu from race pauses without rebuilding the world");
            });
        });
    }

    fn populate_hud(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Redline");
            let label = if self.is_paused { "Resume [P]" } else { "Pause [P]" };
            if ui.button(label).clicked() {
                self.toggle_pause_control();
            }
        });
        ui.label(format!(
            "{} on {}",
            self.menu_vehicle.label(),
            self.active_map.label()
        ));
        if self.champ_mode {
            let race = match self.race.finished {
                true => self.championship.table.races,
                false => self.championship.race_number(),
            };
            let text = format!("Championship  race {race} / {}", championship::RACES);
            ui.colored_label(CHAMP_GOLD, text);
        }
        ui.separator();
        let pose = self.vehicle.pose(&self.engine);
        crate::route_map::details(ui, &pose, &self.planet, &self.race);
        if self.countdown_locks_drive() {
            ui.colored_label(
                egui::Color32::from_rgb(255, 220, 90),
                "Start lights — drive locked",
            );
        }
        ui.separator();
        ui.label("W/↑ throttle   S/↓ brake   A/D steer");
        ui.label("R respawn   Space jump   ,/. roll");
        ui.label("P pause/resume   Esc / Tab race controls");

        egui::CollapsingHeader::new("Camera")
            .default_open(false)
            .show(ui, |ui| {
                ui.add(
                    egui::Slider::new(&mut self.cam_config.distance, 3.0..=40.0).text("Distance"),
                );
                ui.add(egui::Slider::new(&mut self.cam_config.height, 0.4..=8.0).text("Height"));
                ui.add(
                    egui::Slider::new(&mut self.cam_config.azimuth, -consts::PI..=consts::PI)
                        .text("Azimuth"),
                );
                ui.add(
                    egui::Slider::new(&mut self.cam_config.altitude, -0.15..=1.1).text("Altitude"),
                );
                ui.add(egui::Slider::new(&mut self.cam_config.fov, 0.6..=1.6).text("FOV"));
            });

        ui.horizontal(|ui| {
            if ui.button("Menu").clicked() {
                self.open_menu();
            }
            if ui.button("Recover").clicked() {
                self.recover();
            }
            if ui.button("Respawn").clicked() {
                self.respawn();
            }
        });
    }

    fn populate_race_hud(&mut self, ui: &egui::Ui) {
        let ctx = ui.ctx();
        let rect = ctx.content_rect();
        let pose = self.vehicle.pose(&self.engine);
        let (lin, _) = self.engine.get_velocity(self.vehicle.body_handle);
        let lap_time = self.race.current_lap_time();
        let delta = self.ghost_split().filter(|_| self.race.best_lap.is_some());
        let query = planet::query_track(pose.position, &self.planet.track);
        let view = crate::race_hud::HudView {
            hint_time: self.race.time,
            speed: glam::Vec3::from(lin).length(),
            boost: self.vehicle.boost_intensity().max(self.launch_thrust()),
            place: self.live_place(),
            field: self.field_size(),
            lap: self.race.lap,
            laps: self.race.laps_to_win,
            lap_time,
            best_lap: self.race.best_lap,
            delta,
            off_track: planet::off_track_distance(&query, self.planet.track_width),
        };
        let back = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::new("sun_fx"),
        ));
        if let Some(cam) = self.chase.sample(self.render_alpha()) {
            let view_rot = glam::Mat4::look_at_rh(cam.eye, cam.target, cam.up);
            let sun = planet::SUN_DIRECTION.normalize();
            let sun_view = view_rot.transform_vector3(sun);
            crate::race_hud::draw_sun(
                &back,
                rect,
                sun_view,
                cam.eye.normalize_or_zero().dot(sun),
                self.cam_config.fov + cam.fov_kick,
            );
        }
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("race_hud"),
        ));
        crate::race_hud::draw_hud(&painter, rect, &view);
        let s = (rect.height() / 720.0).clamp(0.6, 2.0);
        let size = egui::vec2(176.0, 150.0) * s;
        let map_rect = egui::Rect::from_min_size(
            rect.right_bottom() - size - egui::vec2(26.0, 24.0) * s,
            size,
        );
        let rivals = self
            .ai_drivers
            .iter()
            .map(|driver| driver.vehicle.pose(&self.engine).position);
        crate::route_map::draw(&painter, map_rect, &pose, &self.planet, &self.race, &query, rivals);
    }

    fn follow_camera(&mut self) -> blade_engine::FrameCamera {
        let cam = self.chase.sample(self.render_alpha()).unwrap_or(feel::CamPose {
            eye: glam::Vec3::ONE * 1e3,
            target: glam::Vec3::ZERO,
            up: glam::Vec3::Y,
            fov_kick: 0.0,
        });
        let view = glam::Mat4::look_at_rh(cam.eye, cam.target, cam.up);
        let (_, rot, trans) = view.inverse().to_scale_rotation_translation();
        // Per-frame camera journal for jitter analysis (RUST_LOG=redline::cam=debug).
        let fwd = rot * -glam::Vec3::Z;
        let radial = trans.normalize_or_zero();
        log::debug!(
            target: "redline::cam",
            "cam frame={} t={:.4} fwd={:.6},{:.6},{:.6} up={:.6},{:.6},{:.6}",
            self.frame_index,
            self.sim_time - (1.0 - self.render_alpha()) * PHYSICS_DT,
            fwd.x, fwd.y, fwd.z, radial.x, radial.y, radial.z
        );
        self.frame_index = self.frame_index.wrapping_add(1);
        blade_engine::FrameCamera {
            transform: blade_engine::Transform {
                position: trans.into(),
                orientation: rot.into(),
            },
            fov_y: self.cam_config.fov + cam.fov_kick,
        }
    }
}

/// Elliptical band of triangles around `focus`: each stop is (radius as a
/// fraction of `radii`, vertex color), inner to outer.
fn push_ring(
    mesh: &mut egui::Mesh,
    focus: egui::Pos2,
    radii: egui::Vec2,
    stops: &[(f32, egui::Color32)],
) {
    const SEGMENTS: u32 = 48;
    let base = mesh.vertices.len() as u32;
    let n = stops.len() as u32;
    for k in 0..SEGMENTS {
        let a = k as f32 / SEGMENTS as f32 * consts::TAU;
        let dir = egui::vec2(a.cos() * radii.x, a.sin() * radii.y);
        for &(at, color) in stops {
            mesh.colored_vertex(focus + dir * at, color);
        }
    }
    for k in 0..SEGMENTS {
        let (c0, c1) = (base + k * n, base + ((k + 1) % SEGMENTS) * n);
        for s in 0..n - 1 {
            mesh.add_triangle(c0 + s, c0 + s + 1, c1 + s + 1);
            mesh.add_triangle(c0 + s, c1 + s + 1, c1 + s);
        }
    }
}
