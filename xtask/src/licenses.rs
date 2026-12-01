//! Generate notices from local locked dependencies; never contact a service.
pub fn run(check: bool) -> Result<(), String> {
    let mut command = std::process::Command::new("pwsh");
    command
        .args(["-NoProfile", "-File"])
        .arg(crate::root().join("scripts/Generate-Licenses.ps1"));
    if check {
        command.arg("-Check");
    }
    if !command
        .status()
        .map_err(|_| "고지 생성기를 실행하지 못했습니다.")?
        .success()
    {
        return Err("제삼자 라이선스 고지 검사 실패".into());
    }
    Ok(())
}
