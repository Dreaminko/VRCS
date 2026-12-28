use std::sync::{Arc, Mutex};
use std::time::Instant;

use tauri::{AppHandle, Emitter, Manager};

use super::backend::{Backend, CursorTarget, OverlayKind};
use super::bridge::BridgeCoordinator;
use super::interaction::{Hit, Key, Kind, Router, Sample, Surface};
use super::player_audio_ui::{Action, Prompt};
use super::pose::SpaceId;
use super::surface::{SurfaceHub, SurfaceRenderer};
use super::surface_protocol::{SurfaceId, SurfaceView};

pub fn activate(
    app: &AppHandle,
    bridge: &Mutex<BridgeCoordinator>,
    surface: SurfaceId,
    request_id: u32,
    action: Action,
) {
    enum Outcome {
        Scroll(f32),
        Decision(super::player_audio_ui::Decision),
    }
    let outcome = {
        let Ok(bridge) = bridge.lock() else { return };
        if !bridge.active()
            || bridge.player_audio().notice.as_ref().map(|p| p.request_id) != Some(request_id)
        {
            return;
        }
        match action {
            Action::Previous => Some(Outcome::Scroll(-0.85)),
            Action::Next => Some(Outcome::Scroll(0.85)),
            Action::Cancel | Action::Confirm => bridge
                .player_audio_decision(request_id, action == Action::Confirm)
                .map(Outcome::Decision),
        }
    };
    match outcome {
        Some(Outcome::Scroll(delta)) => {
            if let Err(error) = app.state::<SurfaceHub>().scroll(app, surface, delta) {
                tracing::debug!(%error, "VR consent scroll unavailable");
            }
        }
        Some(Outcome::Decision(decision)) => {
            if let Err(error) = app.emit_to("main", "vr-overlay-player-audio-decision", decision) {
                tracing::warn!(%error, "VR consent decision unavailable");
            }
        }
        None => {}
    }
}

pub struct Runtime {
    renderer: SurfaceRenderer,
    router: Router,
    identity: Option<(u32, u32, SpaceId)>,
    pose: Option<[[f32; 4]; 3]>,
    notice: Option<Prompt>,
    pointer: Option<CursorTarget>,
    last_input: Instant,
    error: Option<String>,
    snapshot: Arc<(u32, bool, Option<Prompt>)>,
}

impl Default for Runtime {
    fn default() -> Self {
        Self {
            renderer: SurfaceRenderer::new(SurfaceId::PlayerAudio),
            router: Router::default(),
            identity: None,
            pose: None,
            notice: None,
            pointer: None,
            last_input: Instant::now(),
            error: None,
            snapshot: Default::default(),
        }
    }
}

impl Runtime {
    pub fn active(&self) -> bool {
        self.notice.is_some()
    }

    pub fn reset(&mut self) {
        self.renderer.reset();
        self.router.cancel();
        self.identity = None;
        self.pose = None;
        self.notice = None;
        self.pointer = None;
    }

    pub fn finish_surfaces(&mut self, app: &AppHandle, backend: Option<&mut Backend>) {
        self.renderer
            .finish_tick(app, backend, OverlayKind::PlayerAudio);
    }

    pub fn stop_surfaces(&mut self, app: &AppHandle, backend: Option<&mut Backend>) {
        self.renderer.stop(app, backend, OverlayKind::PlayerAudio);
    }

    pub fn confirm_frames(&mut self, app: &AppHandle, accepted: bool) {
        self.renderer.confirm_frame(app, accepted);
    }

    pub fn sync_cursor(&mut self, backend: &mut Backend) {
        if let Err(error) = backend.update_cursor(self.pointer) {
            tracing::debug!(%error, "VR consent cursor unavailable");
        }
    }

    pub fn update_pointer(&mut self, app: &AppHandle, backend: &mut Backend) {
        if backend.system_dashboard_visible() || !backend.visible(OverlayKind::PlayerAudio) {
            self.pointer = None;
        } else {
            self.sample(app, backend);
        }
        self.sync_cursor(backend);
    }

    fn sample(&mut self, app: &AppHandle, backend: &Backend) -> Option<(Vec<Sample>, Key)> {
        let (epoch, request, origin) = self.identity?;
        let surfaces = app.state::<SurfaceHub>();
        let layout = surfaces.layout(SurfaceId::PlayerAudio)?;
        let contour = surfaces.pointer_layout(SurfaceId::PlayerAudio)?;
        // This router has its own key domain and never routes events into the OCR reader.
        let key = Key {
            surface: Surface::Reader,
            generation: (u64::from(epoch) << 32) | u64::from(layout.key.generation),
            revision: (u64::from(request) << 32) | u64::from(layout.key.revision),
        };
        let inputs = backend.pointer_inputs();
        let pointers: Vec<_> = inputs
            .iter()
            .filter_map(|input| {
                let ray = backend.pointer_pose(input.pointer)?;
                if ray.space != origin {
                    return None;
                }
                let hit = backend.intersect(OverlayKind::PlayerAudio, input.device, ray)?;
                contour
                    .pointer_contains(hit.point)
                    .then_some((input.device.0, hit, input.scroll_y))
            })
            .collect();
        let candidates: Vec<_> = pointers.iter().map(|p| (p.0, p.1.distance)).collect();
        let selected = self.router.select_pointer_device(&candidates);
        let pointer = pointers.iter().find(|p| Some(p.0) == selected);
        self.pointer = pointer.map(|p| CursorTarget {
            kind: OverlayKind::PlayerAudio,
            position: p.1.position,
            origin,
            panel: p.1.panel,
            panel_width: p.1.panel_width,
            texture_width: SurfaceId::PlayerAudio.size().0,
        });
        let now = Instant::now();
        if let Some(pointer) = pointer {
            let delta = -pointer.2
                * now
                    .saturating_duration_since(self.last_input)
                    .as_secs_f32()
                    .min(0.05)
                * 1.5;
            let _ = surfaces.scroll(app, SurfaceId::PlayerAudio, delta);
        }
        self.last_input = now;
        let samples = inputs
            .iter()
            .map(|input| Sample {
                device: input.device.0,
                trigger: input.trigger,
                grip: input.grip,
                hit: pointers
                    .iter()
                    .find(|p| p.0 == input.device.0)
                    .and_then(|p| {
                        layout.hit(p.1.point).map(|region| Hit {
                            key,
                            region,
                            point: p.1.point,
                            distance: p.1.distance,
                        })
                    }),
            })
            .collect();
        Some((samples, key))
    }

    pub fn tick(
        &mut self,
        app: &AppHandle,
        backend: &mut Backend,
        bridge: &Mutex<BridgeCoordinator>,
        business: bool,
    ) -> bool {
        if business {
            self.snapshot = Arc::new(
                bridge
                    .lock()
                    .map(|bridge| {
                        let controls = bridge.snapshot();
                        (
                            controls.owner_epoch,
                            controls.dark,
                            bridge.player_audio().notice.clone(),
                        )
                    })
                    .unwrap_or_default(),
            );
        }
        let snapshot = self.snapshot.clone();
        let (epoch, dark, notice) = snapshot.as_ref();
        let (epoch, dark) = (*epoch, *dark);
        let dashboard = backend.system_dashboard_visible();
        let Some(notice) = notice
            .as_ref()
            .filter(|_| bridge.lock().is_ok_and(|bridge| bridge.owns_epoch(epoch)))
        else {
            self.notice = None;
            self.identity = None;
            self.pointer = None;
            self.router.cancel();
            backend.hide(OverlayKind::PlayerAudio);
            return false;
        };
        if business {
            self.notice = Some(notice.clone());
        }
        if dashboard {
            self.router.cancel();
            self.pointer = None;
            self.identity = None;
            backend.hide(OverlayKind::PlayerAudio);
            return true;
        }
        let Ok((head, _, origin)) = backend.ocr_tracking() else {
            self.router.cancel();
            self.pointer = None;
            self.identity = None;
            backend.hide(OverlayKind::PlayerAudio);
            return true;
        };
        if self.identity != Some((epoch, notice.request_id, origin)) {
            self.router.cancel();
            self.pose = Some(crate::vr_overlay::dialogue::in_front(head));
            self.identity = Some((epoch, notice.request_id, origin));
            self.last_input = Instant::now();
        }
        let mut hovered = None;
        let mut pressed = None;
        if let Some((samples, key)) = self.sample(app, backend) {
            let output = self.router.step(&samples, &[key]);
            hovered = output.hover.map(|(_, hit)| hit.region);
            for event in output.events {
                if event.kind == Kind::Up {
                    let action = match event.hit.region {
                        0 => Action::Cancel,
                        1 => Action::Confirm,
                        2 => Action::Previous,
                        _ => Action::Next,
                    };
                    activate(
                        app,
                        bridge,
                        SurfaceId::PlayerAudio,
                        notice.request_id,
                        action,
                    );
                }
            }
            if self.router.active() {
                pressed = hovered;
            }
        } else {
            self.router.cancel();
            self.pointer = None;
        }
        let result = backend
            .ensure_player_audio(self.pose.expect("consent pose"), origin)
            .and_then(|_| {
                let visible = if business {
                    self.renderer.present(
                        app,
                        backend,
                        OverlayKind::PlayerAudio,
                        SurfaceView::PlayerAudio {
                            dark,
                            notice: notice.clone(),
                        },
                        hovered,
                        pressed,
                    )?
                } else {
                    self.renderer.refresh(
                        app,
                        backend,
                        OverlayKind::PlayerAudio,
                        Some((hovered, pressed, None)),
                    )?
                };
                if visible {
                    backend.show(OverlayKind::PlayerAudio)
                } else {
                    backend.hide(OverlayKind::PlayerAudio);
                    Ok(())
                }
            });
        match result {
            Ok(()) => self.error = None,
            Err(error) => {
                if self.error.as_ref() != Some(&error) {
                    tracing::warn!(%error, "VR consent overlay unavailable");
                }
                self.error = Some(error);
                backend.reset(OverlayKind::PlayerAudio);
                self.renderer.reset();
            }
        }
        true
    }
}
