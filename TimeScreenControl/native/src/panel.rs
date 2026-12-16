use super::*;
use egui::{self as eg, *};
use std::sync::mpsc::{channel, Receiver};
use update::Package;
const INK: Color32 = Color32::from_rgb(25, 41, 66);
const BLUE: Color32 = Color32::from_rgb(40, 85, 208);
const MUTED: Color32 = Color32::from_rgb(80, 100, 126);
const BG: Color32 = Color32::from_rgb(240, 244, 251);
const TABS: [&str; 5] = ["Защита", "Расписание", "Перерывы", "Связь", "Программа"];
type UpdateResult = Result<Option<Package>>;
use egui_winit as _;
struct Panel {
    original: V,
    c: V,
    users: Vec<String>,
    current: String,
    tab: usize,
    demo: bool,
    password: String,
    repeat: String,
    note: String,
    error: bool,
    pending: Option<Receiver<UpdateResult>>,
    package: Option<Package>,
    notice: String,
    confirm: bool,
    exit: bool,
    remote: V,
    last_refresh: std::time::Instant,
}
fn card(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(Color32::WHITE)
        .corner_radius(16)
        .inner_margin(18)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(222, 230, 242)))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(title).size(18.).strong().color(INK));
            ui.add_space(6.);
            body(ui);
        });
    ui.add_space(8.);
}
fn hint(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).size(14.).color(MUTED));
}
fn primary(ui: &mut Ui, label: &str) -> bool {
    ui.add(
        Button::new(RichText::new(label).color(Color32::WHITE).strong())
            .fill(BLUE)
            .corner_radius(9)
            .min_size(vec2(110., 36.)),
    )
    .clicked()
}
fn toggle(ui: &mut Ui, label: &str, v: &mut V) {
    let mut on = *v == true;
    ui.horizontal_wrapped(|ui| {
        let (r, response) = ui.allocate_exact_size(vec2(44., 26.), Sense::click());
        let b = ui.selectable_label(false, label);
        if response.clicked() || b.clicked() {
            on = !on;
            *v = json!(on)
        }
        ui.painter().rect_filled(
            r,
            13.,
            if on {
                BLUE
            } else {
                Color32::from_rgb(162, 177, 197)
            },
        );
        ui.painter().circle_filled(
            pos2(
                if on { r.right() - 13. } else { r.left() + 13. },
                r.center().y,
            ),
            10.,
            Color32::WHITE,
        );
    });
}
fn clock_field(ui: &mut Ui, v: &mut V) {
    let mut text = v.as_str().unwrap_or("").to_string();
    if ui
        .add(
            TextEdit::singleline(&mut text)
                .desired_width(60.)
                .char_limit(5)
                .hint_text("ЧЧ:ММ"),
        )
        .changed()
    {
        *v = json!(text)
    }
}
fn number(ui: &mut Ui, v: &mut V, max: u64) {
    let mut n = v.as_u64().unwrap_or(1);
    if ui
        .add(DragValue::new(&mut n).range(1..=max).suffix(" мин"))
        .changed()
    {
        *v = json!(n)
    }
}
impl Panel {
    fn new(demo: bool) -> Result<Self> {
        let (mut c, current, mut users) = if demo {
            let mut c = defaults();
            c["controlled_users"] = json!(["Настя"]);
            c["enabled"] = json!(true);
            c["intervals"] = ui::intervals("08:00-21:00 12345\n09:00-22:00 67")?;
            (
                c,
                "Александр".into(),
                vec!["Александр".into(), "Настя".into()],
            )
        } else {
            (config()?, win::current()?, win::users()?)
        };
        for u in c["controlled_users"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(V::as_str)
        {
            if !users.iter().any(|a| key(a) == key(u)) {
                users.push(u.into())
            }
        }
        if c.get("auto_update").is_none() {
            c["auto_update"] = json!(true)
        }
        let mut panel = Self {
            original: c.clone(),
            c,
            users,
            current,
            tab: 0,
            demo,
            password: String::new(),
            repeat: String::new(),
            note: String::new(),
            error: false,
            pending: None,
            package: None,
            notice: "Обновления не проверялись".into(),
            confirm: false,
            exit: false,
            remote: V::Null,
            last_refresh: std::time::Instant::now(),
        };
        if !demo && panel.c["auto_update"] == true {
            panel.check()
        }
        Ok(panel)
    }
    fn check(&mut self) {
        if self.demo || self.pending.is_some() {
            return;
        }
        self.notice = "Проверяем GitHub…".into();
        self.package = None;
        let (tx, rx) = channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(update::check().and_then(|p| {
                if let Some(a) = &p {
                    a.download()?
                }
                Ok(p)
            }));
        });
    }
    fn dirty(&self) -> bool {
        self.c != self.original || !self.password.is_empty() || !self.repeat.is_empty()
    }
    fn save(&mut self) -> Result<()> {
        ensure!(!self.demo, "Режим просмотра");
        validate(&self.c)?;
        ensure!(self.password == self.repeat, "Пароли различаются");
        let mut next = self.c.clone();
        if !self.password.is_empty() || next["password_hash"].is_null() {
            ensure!(
                self.password.chars().count() >= 4 && self.password.len() <= 72,
                "Задайте пароль от 4 символов до 72 байт"
            );
            next["password_hash"] = json!(bcrypt::hash(&self.password, 12)?)
        }
        change(|v| {
            ensure!(
                remote::export(v) == remote::export(&self.original)
                    && v["password_hash"] == self.original["password_hash"]
                    && v["auto_update"].as_bool().unwrap_or(true) == self.original["auto_update"],
                "Настройки изменились. Откройте окно заново"
            );
            for k in FIELDS.into_iter().chain(["password_hash", "auto_update"]) {
                v[k] = next[k].clone()
            }
            Ok(())
        })?;
        if self.original["auto_update"] != true && next["auto_update"] == true {
            self.check()
        }
        self.password.clear();
        self.repeat.clear();
        self.original = next.clone();
        self.c = next;
        Ok(())
    }
    fn result(&mut self, r: Result<()>, msg: &str) {
        self.error = r.is_err();
        self.note = match r {
            Ok(()) => msg.into(),
            Err(e) => e.to_string(),
        }
    }
    fn submit(&mut self) {
        let r = self.save();
        self.result(
            r,
            &format!("Сохранено в {}", Local::now().format("%H:%M:%S")),
        )
    }
    fn protection(&mut self, ui: &mut Ui) {
        card(ui, "Контроль времени", |ui| {
            toggle(ui, "Включить защиту", &mut self.c["enabled"]);
            toggle(ui, "Показывать таймер", &mut self.c["show_timer"]);
            hint(
                ui,
                "Перетащите таймер мышью. Windows запомнит его место для этой учётной записи.",
            );
        });
        card(ui, "Кого контролировать", |ui| {
            let list = self.c["controlled_users"].as_array_mut().unwrap();
            for name in &self.users {
                let matches = |v: &V| key(v.as_str().unwrap_or("")) == key(name);
                let mut on = list.iter().any(matches);
                ui.horizontal_wrapped(|ui| {
                    if ui.checkbox(&mut on, name).changed() {
                        if on {
                            list.push(json!(name))
                        } else {
                            list.retain(|v| !matches(v))
                        }
                    }
                    if key(name) == key(&self.current) {
                        hint(ui, "Текущий сеанс")
                    }
                });
            }
            if list.is_empty() {
                hint(ui, "Никто не выбран. Блокировки не будет.")
            }
        });
        card(ui, "Пароль родителя", |ui| {
            hint(
                ui,
                if self.c["password_hash"].is_null() {
                    "Задайте пароль для разблокировки. Минимум 4 символа."
                } else {
                    "Оставьте поля пустыми, чтобы сохранить пароль."
                },
            );
            ui.horizontal_wrapped(|ui| {
                for (s, label) in [
                    (&mut self.password, "Новый пароль"),
                    (&mut self.repeat, "Повторите пароль"),
                ] {
                    ui.add(
                        TextEdit::singleline(s)
                            .password(true)
                            .hint_text(label)
                            .desired_width(202.),
                    );
                }
            });
        });
        card(ui, "Фон блокировки", |ui| {
            hint(ui, "Изменения фона применяются сразу.");
            ui.add_enabled_ui(!self.demo, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Выбрать фото…").clicked() {
                        let r = unsafe {
                            background::choose(
                                windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow(),
                            )
                        };
                        self.result(r, "Диалог выбора закрыт")
                    }
                    if ui.button("Вернуть стандартный").clicked() {
                        let p = dir().join("lock_background.jpg");
                        if p.exists() {
                            self.result(std::fs::remove_file(p).map_err(Into::into), "Фон сброшен")
                        }
                    }
                });
            });
        });
    }
    fn schedule(&mut self, ui: &mut Ui) {
        hint(ui,"Укажите разрешённое время. Если конец раньше начала, интервал продолжится после полуночи.");
        let a = self.c["intervals"].as_array_mut().unwrap();
        let mut remove = None;
        if a.is_empty() {
            hint(ui, "Без интервалов доступ разрешён круглосуточно.")
        }
        for (i, item) in a.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                card(ui, &format!("Интервал {}", i + 1), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("С");
                        clock_field(ui, &mut item["start"]);
                        ui.label("до");
                        clock_field(ui, &mut item["end"]);
                        if ui.button("Удалить").clicked() {
                            remove = Some(i)
                        }
                    });
                    let days = item["days"].as_array_mut().unwrap();
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        ui.spacing_mut().button_padding.x = 5.;
                        for (d, label) in ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"]
                            .iter()
                            .enumerate()
                        {
                            let v = json!(d);
                            let on = days.contains(&v);
                            if ui
                                .add(
                                    Button::new(RichText::new(*label).color(if on {
                                        Color32::WHITE
                                    } else {
                                        INK
                                    }))
                                    .fill(if on { BLUE } else { BG })
                                    .min_size(vec2(34., 32.)),
                                )
                                .clicked()
                            {
                                if on {
                                    days.retain(|n| n != &v)
                                } else {
                                    days.push(v);
                                    days.sort_by_key(V::as_u64)
                                }
                            }
                        }
                    });
                    if days.is_empty() {
                        ui.colored_label(Color32::DARK_RED, "Выберите хотя бы один день");
                    }
                    if item["start"] == item["end"]
                        || ["start", "end"].iter().any(|k| {
                            let s = item[*k].as_str().unwrap_or("");
                            s.len() != 5 || chrono::NaiveTime::parse_from_str(s, "%H:%M").is_err()
                        })
                    {
                        ui.colored_label(Color32::DARK_RED, "Введите разное время в формате ЧЧ:ММ");
                    }
                })
            });
        }
        if let Some(i) = remove {
            a.remove(i);
        }
        if a.len() < 100 && ui.button("+  Добавить интервал").clicked() {
            a.push(json!({"start":"08:00","end":"21:00","days":[0,1,2,3,4,5,6]}))
        }
    }
    fn breaks(&mut self, ui: &mut Ui) {
        card(ui, "Регулярный отдых", |ui| {
            toggle(ui, "Включить перерывы", &mut self.c["break_enabled"]);
            ui.add_enabled_ui(self.c["break_enabled"] == true, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("После работы");
                    number(ui, &mut self.c["work_duration_minutes"], 1440);
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Перерыв");
                    number(ui, &mut self.c["break_duration_minutes"], 180);
                });
            });
            hint(ui,"Таймер предупредит за 10, 5 и 1 минуту. Время учитывается отдельно для каждого выбранного пользователя.");
        });
    }
    fn link(&mut self, ui: &mut Ui) {
        card(ui, "Управление с телефона", |ui| {
            ui.hyperlink_to("Открыть time.k-alex.ru", "https://time.k-alex.ru/");
            let on = self.remote["enabled"] == true;
            if on && self.remote["paired"] == true {
                ui.label("Компьютер связан");
            } else if on {
                hint(
                    ui,
                    "В кабинете выберите «Добавить устройство» и введите код.",
                );
                let t = Local::now().timestamp();
                if self.remote["registered"] == true
                    && t - self.remote["last_success"].as_i64().unwrap_or(0) < 60
                {
                    if let Ok(code) = remote::code(&self.remote, t) {
                        ui.label(RichText::new(code).size(36.).color(BLUE));
                        hint(ui, format!("Новый код через {} с", 60 - t % 60))
                    }
                } else {
                    hint(ui, "Ждём подтверждения от сервера…")
                }
            } else {
                hint(ui, "Связь с сайтом отключена.")
            }
            if ui
                .add_enabled(
                    !self.demo,
                    Button::new(if on {
                        "Отключить связь"
                    } else {
                        "Связать с сайтом"
                    }),
                )
                .clicked()
            {
                let r = remote::enable(&std::env::var("COMPUTERNAME").unwrap_or("PC".into()), !on);
                self.result(r, "Настройка связи сохранена");
                self.remote = read("remote_state.json").unwrap_or_default();
            }
            hint(ui, "Подключение и отключение применяются сразу.");
        });
    }
    fn about(&mut self, ui: &mut Ui) {
        card(ui, "TimeScreen Control", |ui| {
            ui.label(format!(
                "Версия {}   ·   Windows x64",
                env!("CARGO_PKG_VERSION")
            ));
            ui.hyperlink_to("Alex   /   k-alex.ru", "https://k-alex.ru/");
            ui.hyperlink_to("Выпуски на GitHub", update::RELEASES);
        });
        card(ui, "Обновления", |ui| {
            toggle(ui, "Загружать автоматически", &mut self.c["auto_update"]);
            hint(ui,"При открытии настроек проверяем стабильные выпуски GitHub. Установка начнётся только после вашего подтверждения.");
            ui.label(&self.notice);
            if ui
                .add_enabled(
                    !self.demo && self.pending.is_none(),
                    Button::new("Проверить сейчас"),
                )
                .clicked()
            {
                self.check()
            }
            if let Some(p) = &self.package {
                if self.dirty() {
                    hint(ui, "Перед обновлением сохраните изменения.")
                } else if primary(ui, "Установить обновление") {
                    let r = p.install();
                    if r.is_ok() {
                        self.exit = false;
                        ui.ctx().send_viewport_cmd(ViewportCommand::Close)
                    }
                    self.result(r, "Запуск установки");
                }
            }
        });
    }
}
impl egui_software_backend::App for Panel {
    fn ui(&mut self, ui: &mut Ui, _: &mut egui_software_backend::SoftwareBackend) {
        self.draw(ui)
    }
}
impl Panel {
    fn draw(&mut self, root: &mut Ui) {
        let context = root.ctx().clone();
        let ctx = &context;
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        if !self.demo && self.tab == 3 && self.last_refresh.elapsed().as_secs() >= 1 {
            self.last_refresh = std::time::Instant::now();
            self.remote = read("remote_state.json").unwrap_or_default()
        }
        if let Some(Ok(r)) = self.pending.as_ref().map(Receiver::try_recv) {
            self.pending = None;
            self.notice = match r {
                Ok(Some(p)) => {
                    let s = format!("Готова версия {}", p.version);
                    self.package = Some(p);
                    s
                }
                Ok(None) => "Новых стабильных версий нет".into(),
                Err(e) => e.to_string(),
            };
        }
        let narrow = ctx.content_rect().width() < 700.;
        if ctx.input(|i| i.viewport().close_requested()) && self.dirty() && !self.exit && !self.demo
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.exit = true;
        }
        eg::Panel::top("brand")
            .frame(Frame::new().fill(INK).inner_margin(16))
            .show_inside(root, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("TimeScreen")
                            .strong()
                            .size(22.)
                            .color(Color32::WHITE),
                    );
                    ui.label(
                        RichText::new(if self.demo {
                            "Предпросмотр"
                        } else {
                            "Семейный контроль"
                        })
                        .color(Color32::LIGHT_BLUE),
                    );
                    if self.package.is_some() && ui.button("Есть обновление").clicked()
                    {
                        self.tab = 4
                    }
                });
            });
        eg::Panel::bottom("save")
            .frame(Frame::new().fill(Color32::WHITE).inner_margin(14))
            .show_inside(root, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if primary(ui, "Сохранить") {
                        if self.demo {
                            self.note = "Предпросмотр без сохранения".into()
                        } else if selected(&self.c, &self.current) {
                            self.confirm = true
                        } else {
                            self.submit()
                        }
                    }
                    if self.dirty() && ui.button("Отменить").clicked() {
                        self.c = self.original.clone();
                        self.password.clear();
                        self.repeat.clear();
                        self.note.clear()
                    }
                    if !self.note.is_empty() && (self.error || !self.dirty()) {
                        ui.colored_label(
                            if self.error { Color32::DARK_RED } else { MUTED },
                            &self.note,
                        );
                    } else if self.dirty() {
                        hint(ui, "Есть изменения")
                    }
                });
            });
        let mut navigation = |ui: &mut Ui| {
            for (i, label) in TABS.iter().enumerate() {
                let active = i == self.tab;
                if ui
                    .add(
                        Button::new(RichText::new(*label).color(if active {
                            Color32::WHITE
                        } else {
                            INK
                        }))
                        .min_size(vec2(if narrow { 0. } else { 158. }, 36.))
                        .fill(if active { BLUE } else { Color32::TRANSPARENT })
                        .corner_radius(9)
                        .stroke(Stroke::NONE),
                    )
                    .clicked()
                {
                    self.tab = i;
                }
            }
        };
        if narrow {
            eg::Panel::top("nav").show_inside(root, |ui| {
                ui.horizontal_wrapped(&mut navigation);
            });
        } else {
            eg::Panel::left("nav")
                .resizable(false)
                .exact_size(190.)
                .frame(Frame::new().fill(Color32::WHITE).inner_margin(14))
                .show_inside(root, &mut navigation);
        }
        CentralPanel::default()
            .frame(
                Frame::new()
                    .inner_margin(if narrow { 10 } else { 22 })
                    .fill(BG),
            )
            .show_inside(root, |ui| {
                ScrollArea::vertical()
                    .id_salt(self.tab)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.label(RichText::new(TABS[self.tab]).size(25.).color(INK).strong());
                        ui.add_space(8.);
                        match self.tab {
                            0 => self.protection(ui),
                            1 => self.schedule(ui),
                            2 => self.breaks(ui),
                            3 => self.link(ui),
                            _ => self.about(ui),
                        }
                    });
            });
        if self.confirm || self.exit {
            Modal::new(Id::new("confirm")).show(ctx,|ui|{
 ui.set_max_width(320.);
 ui.label(if self.exit{"Закрыть без сохранения изменений?"}else{"Текущая учётная запись выбрана для контроля. Рабочий стол может сразу заблокироваться. Продолжить?"});
 ui.horizontal(|ui|{
 if ui.button("Назад").clicked(){self.confirm=false;self.exit=false}
 if ui.button(if self.exit{"Закрыть"}else{"Применить"}).clicked(){if self.exit{ctx.send_viewport_cmd(ViewportCommand::Close)}else{self.confirm=false;self.submit()}}
 });
 });
        }
    }
}
#[test]
fn responsive_layout() -> Result<()> {
    for width in [350., 480., 699., 700., 920., 1280.] {
        let ctx = eg::Context::default();
        let mut panel = Panel::new(true)?;
        apply_style(&ctx);
        for tab in 0..5 {
            panel.tab = tab;
            for _ in 0..2 {
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 420.))),
                    ..Default::default()
                };
                let output = ctx.run_ui(input, |ctx| panel.draw(ctx));
                assert!(!output.shapes.is_empty());
                for shape in &output.shapes {
                    if let eg::Shape::Text(t) = &shape.shape {
                        let rect = t.visual_bounding_rect().intersect(shape.clip_rect);
                        if rect.is_positive() {
                            assert!(
                                rect.right() <= width + 1. && rect.left() >= -1.,
                                "width {width}, tab {tab} {rect:?}"
                            );
                        }
                    }
                }
            }
        }
    }
    Ok(())
}
#[test]
fn render_preview() -> Result<()> {
    use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
    for (w, h, tab) in [(900, 680, 0), (360, 620, 1)] {
        let ctx = eg::Context::default();
        let mut panel = Panel::new(true)?;
        apply_style(&ctx);
        panel.tab = tab;
        let mut renderer = EguiSoftwareRender::new(ColorFieldOrder::Bgra);
        let mut pixels = vec![[0u8; 4]; w * h];
        for _ in 0..2 {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32))),
                ..Default::default()
            };
            let output = ctx.run_ui(input, |ui| panel.draw(ui));
            let shapes = ctx.tessellate(output.shapes, output.pixels_per_point);
            renderer.render(
                &mut BufferMutRef::new(&mut pixels, w, h),
                &shapes,
                &output.textures_delta,
                output.pixels_per_point,
            );
        }
        assert!(pixels.iter().any(|p| p[0] != p[2]));
        if std::env::var_os("TIMESCREEN_RENDER").is_some() {
            std::fs::write(format!("target/preview{w}.bgra"), pixels.as_flattened())?;
        }
    }
    Ok(())
}
pub fn open(demo: bool) -> Result<()> {
    let mut state = Some(Panel::new(demo)?);
    let opts = egui_software_backend::SoftwareBackendAppConfiguration::new().viewport_builder(
        ViewportBuilder::default()
            .with_title("TimeScreen Control")
            .with_icon(IconData {
                rgba: include_bytes!("../assets/icon.rgba").to_vec(),
                width: 64,
                height: 64,
            })
            .with_inner_size([900., 680.])
            .with_min_inner_size([350., 385.]),
    );
    egui_software_backend::run_app_with_software_backend(opts, move |ctx| {
        apply_style(&ctx);
        state.take().unwrap()
    })
    .map_err(|e| anyhow::anyhow!("{e:?}"))
}
fn apply_style(ctx: &eg::Context) {
    let mut style = Style {
        visuals: Visuals::light(),
        ..Default::default()
    };
    style.spacing.item_spacing = vec2(8., 9.);
    style.spacing.button_padding = vec2(10., 7.);
    style.spacing.interact_size.y = 30.;
    style.visuals.text_edit_bg_color = Some(BG);
    style.visuals.widgets.inactive.bg_stroke =
        Stroke::new(1.0_f32, Color32::from_rgb(195, 209, 231));
    style.visuals.override_text_color = Some(INK);
    for t in [TextStyle::Body, TextStyle::Button] {
        style.text_styles.insert(t, FontId::proportional(16.));
    }
    ctx.set_global_style(style);
}
