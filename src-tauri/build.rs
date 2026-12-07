// Сборка Tauri с пользовательским манифестом Windows: требуем повышение
// прав через UAC при обычном запуске собранного TuneX.exe.
// Механизм: learn.microsoft.com/windows/win32/sbscs/application-manifests
//
// Важный нюанс: resource.lib от tauri-build (иконки и манифест) линкуется
// во ВСЕ бинарники пакета, включая тестовые, поэтому у tauri-build манифест
// отключён (new_without_app_manifest), а наш встраивается линковочными
// аргументами cargo:rustc-link-arg-bins — они применяются только к bin-целям,
// и `cargo test` не требует повышения прав (без os error 740).
// /MANIFESTUAC:NO убирает дефолтный UAC-фрагмент линкера (asInvoker):
// без него mt.exe видит два конфликтующих уровня прав (c1010001).

use std::path::Path;

/// Полный манифест приложения: зависимость от Common-Controls 6.0 (как в
/// tauri-build по умолчанию), запрошенный уровень прав «администратор»,
/// поддерживаемые версии ОС и PerMonitorV2-масштабирование.
const APP_MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity
        type="win32"
        name="Microsoft.Windows.Common-Controls"
        version="6.0.0.0"
        processorArchitecture="*"
        publicKeyToken="6595b64144ccf1df"
        language="*"
      />
    </dependentAssembly>
  </dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="requireAdministrator" uiAccess="false" />
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <!-- Windows 10 и Windows 11 -->
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}" />
    </application>
  </compatibility>
  <asmv3:application xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
    <asmv3:windowsSettings xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">
      <dpiAwareness>PerMonitorV2</dpiAwareness>
    </asmv3:windowsSettings>
  </asmv3:application>
</assembly>"#;

fn main() {
    // Tauri: иконки и прочие ресурсы, но без манифеста — его встраиваем сами.
    let attributes = tauri_build::WindowsAttributes::new_without_app_manifest();
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(attributes))
        .expect("не удалось выполнить tauri-build");

    // Манифест нужен только на Windows; тип значения линковщик понимает в MSVC.
    let env_msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let target_windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    if !(env_msvc && target_windows) {
        return;
    }

    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR задаётся cargo");
    let manifest_path = Path::new(&out_dir).join("tunex-app.manifest");
    std::fs::write(&manifest_path, APP_MANIFEST).expect("манифест должен записываться");

    // /MANIFEST:EMBED,ID=1 заменяет дефолтный манифест rustc на наш.
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED,ID=1");
    println!(
        "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
        manifest_path.display()
    );
}
