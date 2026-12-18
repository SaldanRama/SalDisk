//! Pembersihan terjadwal lewat Task Scheduler Windows. Hanya kelompok Aman yang dipilih pengguna,
//! dengan pemeriksaan yang sama seperti pembersihan biasa.

use crate::clean::{self, Cleaner};
use crate::rules::{Classifier, Env, Rule};
use crate::{scan, win};
use std::os::windows::process::CommandExt;
use std::process::Command;

pub const ARG: &str = "--bersihkan-terjadwal";
const TASK: &str = "SalDisk pembersihan cache";

#[derive(Clone, PartialEq, Debug)]
pub struct Plan {
    pub on: bool,
    pub every_days: u32,
    pub rules: Vec<Rule>,
    /// Lokasi SalDisk.exe yang tercatat di jadwal.
    pub program: String,
}

impl Default for Plan {
    fn default() -> Plan {
        let rules = vec![Rule::Temp, Rule::Browser, Rule::AppCache, Rule::Updater, Rule::Crash, Rule::WebCache];
        Plan { on: false, every_days: 7, rules, program: String::new() }
    }
}

/// Kelompok yang bisa dibersihkan tanpa administrator.
pub fn choices() -> impl Iterator<Item = Rule> {
    Rule::ALL.into_iter().filter(|r| !r.info().needs_admin)
}

fn file(dir: &str, name: &str) -> String {
    format!(r"{dir}\{name}")
}

impl Plan {
    pub fn load(dir: &str) -> Plan {
        let mut p = Plan::default();
        for line in std::fs::read_to_string(file(dir, "jadwal.txt")).unwrap_or_default().lines() {
            match line.split_once('=') {
                Some(("menyala", v)) => p.on = v == "ya",
                Some(("hari", v)) => p.every_days = v.parse().unwrap_or(7).clamp(1, 30),
                Some(("kelompok", v)) => p.rules = choices().filter(|r| v.split(',').any(|n| n == format!("{r:?}"))).collect(),
                Some(("program", v)) => p.program = v.into(),
                _ => {}
            }
        }
        p
    }

    pub fn save(&self, dir: &str) -> bool {
        let rules: Vec<String> = self.rules.iter().map(|r| format!("{r:?}")).collect();
        let on = if self.on { "ya" } else { "tidak" };
        let text = format!("menyala={on}\nhari={}\nkelompok={}\nprogram={}\n", self.every_days, rules.join(","), self.program);
        std::fs::create_dir_all(dir).is_ok() && std::fs::write(file(dir, "jadwal.txt"), text).is_ok()
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Jalan siang hari. Bila komputer mati saat itu, dijalankan begitu menyala.
pub fn xml(program: &str, every_days: u32, today: [u16; 6]) -> String {
    let [y, m, d, ..] = today;
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Membersihkan cache yang dipilih di SalDisk.</Description></RegistrationInfo>
  <Triggers><CalendarTrigger><StartBoundary>{y:04}-{m:02}-{d:02}T12:00:00</StartBoundary><ScheduleByDay><DaysInterval>{every_days}</DaysInterval></ScheduleByDay></CalendarTrigger></Triggers>
  <Principals><Principal id="Author"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <StartWhenAvailable>true</StartWhenAvailable>
    <ExecutionTimeLimit>PT1H</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{}</Command><Arguments>{ARG}</Arguments></Exec></Actions>
</Task>"#,
        escape(program)
    )
}

fn schtasks(args: &[&str]) -> bool {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let exe = format!(r"{}\System32\schtasks.exe", std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()));
    Command::new(exe).args(args).creation_flags(CREATE_NO_WINDOW).output().is_ok_and(|o| o.status.success())
}

pub fn register(task: &str, program: &str, every_days: u32, dir: &str) -> bool {
    let temp = file(dir, "jadwal.xml");
    let text = xml(program, every_days, win::local_time(win::now()));
    let bytes: Vec<u8> = std::iter::once(0xFEFFu16).chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    let ok = std::fs::create_dir_all(dir).is_ok() && std::fs::write(&temp, bytes).is_ok() && schtasks(&["/Create", "/TN", task, "/XML", &temp, "/F"]);
    let _ = std::fs::remove_file(temp);
    ok
}

pub fn registered(task: &str) -> bool {
    schtasks(&["/Query", "/TN", task])
}

pub fn unregister(task: &str) -> bool {
    schtasks(&["/Delete", "/TN", task, "/F"]) || !registered(task)
}

/// Terapkan rencana: catat di Task Scheduler, lalu simpan. False bila Windows menolak; rencana lama tetap berlaku.
pub fn apply(plan: &mut Plan, dir: &str) -> bool {
    if plan.on {
        plan.program = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    }
    let done = if plan.on { register(TASK, &plan.program, plan.every_days, dir) } else { unregister(TASK) };
    done && plan.save(dir)
}

/// Bila SalDisk.exe dipindah, arahkan jadwal ke tempat barunya. Dipanggil saat aplikasi dibuka.
pub fn follow() {
    use windows_sys::Win32::UI::Shell::FOLDERID_LocalAppData;
    let Some(local) = win::known_folder(&FOLDERID_LocalAppData) else { return };
    let dir = &format!(r"{local}\SalDisk");
    let mut p = Plan::load(dir);
    let here = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    if p.on && (p.program != here || !registered(TASK)) {
        apply(&mut p, dir);
    }
}

/// (kapan, byte, jumlah file) pembersihan terjadwal terakhir.
pub fn last(dir: &str) -> Option<(i64, u64, u64)> {
    let s = std::fs::read_to_string(file(dir, "jadwal-terakhir.txt")).ok()?;
    let mut p = s.trim().split('\t');
    Some((p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?))
}

/// Bersihkan kelompok yang dipilih. Hanya folder data aplikasi yang ditelusuri, jadi selesai dalam hitungan detik.
pub fn clean(env: Env, dir: &str, log: &str) -> Option<(u64, u64)> {
    let plan = Plan::load(dir);
    if !plan.on {
        return None;
    }
    let mut roots = vec![env.local.clone(), env.roaming.clone(), env.local_low.clone()];
    roots.push(format!(r"{}\Microsoft\Windows\WER", env.program_data));
    if plan.rules.contains(&Rule::Dev) {
        // Cache alat pemrograman sebagian berada langsung di profil.
        let _ = win::read_dir(&env.profile, |e| {
            let name = e.name.clone().unwrap_or_default();
            if e.is_dir() && !e.is_link() && name.starts_with('.') {
                roots.push(format!(r"{}\{name}", env.profile));
            }
            true
        });
    }
    roots.retain(|r| win::exists(r));
    let c = Classifier::new(env);
    let found = scan::run_quick(&c, &roots, &scan::Progress::default())?;
    let items: Vec<_> = plan
        .rules
        .iter()
        .filter(|r| !r.info().needs_admin)
        .flat_map(|r| found.safe.get(r).into_iter().flatten())
        .enumerate()
        .map(|(i, f)| clean::target(&found, f, i as u32))
        .collect();
    let r = Cleaner::new(&c, Some(log.into())).delete(&items, &clean::Progress::default());
    let sum = (r.bytes, r.gone.len() as u64);
    let _ = std::fs::write(file(dir, "jadwal-terakhir.txt"), format!("{}\t{}\t{}", win::now(), sum.0, sum.1));
    Some(sum)
}

/// Dipanggil Task Scheduler, tanpa jendela.
pub fn run() {
    if let Some(env) = Env::real() {
        let dir = format!(r"{}\SalDisk", env.local);
        clean(env, &dir, &format!(r"{dir}\riwayat-hapus.txt"));
    }
}
