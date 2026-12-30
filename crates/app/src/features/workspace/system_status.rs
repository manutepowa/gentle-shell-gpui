//! Linux machine readings, independent of the focused tab or remote session.

use super::*;
use std::fs;
use std::io::{BufRead, BufReader};

impl Workspace {
    pub(super) fn with_system_status(
        &self,
        strip: impl IntoElement,
        horizontal: bool,
        cx: &Context<Self>,
    ) -> Div {
        let workspace = cx.entity().downgrade();
        // Measure the whole slot left by the actions and window controls, not
        // the tabs themselves: moving the readings must not change the budget.
        h_flex()
            .flex_1()
            .w_0()
            .min_w_0()
            .relative()
            .child(strip)
            .when(self.status_inline, |row| {
                row.child(div().flex_none().pl_3().child(self.system_status.clone()))
                    .child(div().ml_4().flex_none().w(px(1.)).h_4().bg(ui::border()))
            })
            .child(
                canvas(
                    move |bounds, window, cx| {
                        // Long workspace chip and sidebar controls, plus room for the
                        // Command center and an active tab in horizontal layouts.
                        let navigation = if horizontal { 600. } else { 320. };
                        let readings = 420.;
                        let inline = bounds.size.width
                            >= rems((navigation + readings) / 16.).to_pixels(window.rem_size());
                        let _ = workspace.update(cx, |this, cx| {
                            if this.status_inline != inline {
                                this.status_inline = inline;
                                cx.notify();
                            }
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
    }
}

#[derive(Default, PartialEq)]
struct Readings {
    memory: Option<(String, String)>,
    cpu: Option<u64>,
    battery: Option<u8>,
    clock: Option<(String, String)>,
}

pub(super) struct SystemStatus {
    readings: Readings,
    _poll: Task<()>,
}

impl SystemStatus {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        let poll = cx.spawn(async move |this, cx| {
            let mut previous: Option<(u64, u64)> = None;
            let mut battery = None;
            let mut tick = 0;
            loop {
                let (readings, counters) = cx
                    .background_executor()
                    .spawn(async move {
                        let counters = cpu_ticks();
                        let cpu = previous.zip(counters).and_then(
                            |((old_total, old_idle), (total, idle))| {
                                let elapsed = total.checked_sub(old_total)?;
                                let busy = elapsed.saturating_sub(idle.checked_sub(old_idle)?);
                                (busy * 100 + elapsed / 2).checked_div(elapsed)
                            },
                        );
                        (
                            Readings {
                                memory: memory(),
                                cpu,
                                battery: if tick == 0 {
                                    battery_percent()
                                } else {
                                    battery
                                },
                                clock: local_clock(),
                            },
                            counters,
                        )
                    })
                    .await;
                previous = counters;
                battery = readings.battery;
                tick = (tick + 1) % 6;
                if this
                    .update(cx, |this, cx| {
                        if this.readings != readings {
                            this.readings = readings;
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
                // Align samples to the wall clock so the minute changes on time.
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default();
                let delay = Duration::from_secs(5 - now.as_secs() % 5)
                    - Duration::from_nanos(u64::from(now.subsec_nanos()));
                cx.background_executor().timer(delay).await;
            }
        });
        Self {
            readings: Readings::default(),
            _poll: poll,
        }
    }
}

fn memory() -> Option<(String, String)> {
    let info = fs::read_to_string("/proc/meminfo").ok()?;
    let kib = |key: &str| {
        info.lines()
            .find_map(|line| line.strip_prefix(key))?
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()
    };
    let total = kib("MemTotal:")?;
    let used = total.checked_sub(kib("MemAvailable:")?)?;
    let gb = 1024. * 1024.;
    Some((
        format!("{:.1}", used as f64 / gb),
        format!("/{:.0} GB", total as f64 / gb),
    ))
}

fn cpu_ticks() -> Option<(u64, u64)> {
    let mut line = String::new();
    BufReader::new(fs::File::open("/proc/stat").ok()?)
        .read_line(&mut line)
        .ok()?;
    // Guest times are already counted in user and nice. Count iowait as idle.
    let mut fields = line.strip_prefix("cpu ")?.split_whitespace();
    let mut ticks = [0u64; 8];
    for value in &mut ticks {
        *value = fields.next()?.parse().ok()?;
    }
    Some((ticks.iter().sum(), ticks[3] + ticks[4]))
}

fn battery_percent() -> Option<u8> {
    fs::read_dir("/sys/class/power_supply")
        .ok()?
        .flatten()
        .find_map(|supply| {
            let read = |key: &str| fs::read_to_string(supply.path().join(key)).ok();
            if read("type")?.trim() != "Battery"
                || read("scope").is_some_and(|s| s.trim() == "Device")
            {
                return None;
            }
            read("capacity")?.trim().parse().ok().filter(|n| *n <= 100)
        })
}

fn local_clock() -> Option<(String, String)> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs() as libc::time_t;
    let mut local = std::mem::MaybeUninit::uninit();
    // SAFETY: localtime_r writes to caller-owned storage, initialized on success.
    let time = unsafe { libc::localtime_r(&now, local.as_mut_ptr()).as_ref()? };
    Some((
        format!(
            "{:02}/{:02}/{}",
            time.tm_mday,
            time.tm_mon + 1,
            time.tm_year + 1900
        ),
        format!("{:02}:{:02}", time.tm_hour, time.tm_min),
    ))
}

impl Render for SystemStatus {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let values = &self.readings;
        let metric = || h_flex().flex_none().gap_1p5();
        let accent = ui::accent_icon();
        h_flex()
            .justify_end()
            .flex_wrap()
            .gap_x_5()
            .font_family(ui::mono())
            .text_size(rems(12. / 16.))
            .text_color(ui::fg())
            .when_some(values.memory.clone(), |row, (used, total)| {
                let ram = h_flex()
                    .justify_between()
                    .px(rems(2. / 16.))
                    .w_4()
                    .h(rems(10. / 16.))
                    .border_1()
                    .border_color(accent)
                    .children((0..4).map(|_| div().w(px(1.)).h_1().bg(accent)));
                row.child(
                    metric().child(ram).child(
                        h_flex()
                            .child(used)
                            .child(div().text_color(ui::muted()).child(total)),
                    ),
                )
            })
            .when_some(values.cpu, |row, cpu| {
                row.child(
                    metric()
                        .child(Icon::new(IconName::Cpu).size(rems(1.)).text_color(accent))
                        .child(format!("{cpu}%")),
                )
            })
            .when_some(values.battery, |row, battery| {
                let icon = h_flex()
                    .child(
                        div()
                            .w_4()
                            .h(rems(10. / 16.))
                            .rounded_sm()
                            .border_1()
                            .border_color(accent)
                            .p(px(1.))
                            .child(div().h_full().w(relative(battery as f32 / 100.)).bg(accent)),
                    )
                    .child(div().ml(px(1.)).w(px(1.)).h_1().bg(accent));
                row.child(metric().child(icon).child(format!("{battery}%")))
            })
            .when_some(values.clock.clone(), |row, (date, time)| {
                row.child(
                    h_flex()
                        .flex_none()
                        .gap_3()
                        .border_l_1()
                        .border_color(ui::border())
                        .pl_4()
                        .child(div().text_color(ui::muted()).child(date))
                        .child(div().font_weight(FontWeight::BOLD).child(time)),
                )
            })
    }
}
