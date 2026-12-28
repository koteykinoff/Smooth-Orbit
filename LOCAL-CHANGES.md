# Local build 1.0.2-local.3

This build is based on Smooth Orbit 1.0.2. The public release version remains 1.0.2 so the next newer GitHub release is still offered.

The updater starts PowerShell with CREATE_NO_WINDOW and without DETACHED_PROCESS. A separate runner writes progress, success and failure to the profile's updates/status.json. It checks the installed executable hash, records output in update.log and update.log.errors, and stops waiting after a timeout. The application reads the result again after restart. Installer failures and timeouts no longer leave the application showing an endless installation state.

The installer downloads Core Temp 1.21 portable x64 from the official ALCPU site when it is absent. It verifies the published SHA-256 and ALCPU Authenticode signature, preserves the vendor license files, enables shared memory and creates a Start menu shortcut. The third-party program is downloaded during setup and is not included in the Orbit archive. An existing Core Temp installation in this managed directory is preserved. Set ORBIT_SKIP_TEMPERATURE=1 to skip the optional download. VerifyOnly and TestFolder never install the sensor application.

Core Temp requires Windows administrator approval to read CPU hardware sensors. A fresh interactive Orbit installation starts it after installing the panel. Updating Orbit downloads a missing sensor application without requesting elevation in the background. Use the Start menu shortcut to launch it. GPU temperatures continue to use Orbit's existing readers.

To configure optional Core Temp startup, run Install-CoreTemp.ps1 -RegisterStartup -Start from an administrator-approved PowerShell. This creates a task for the current user. This step is separate from the automatic download.

The local source changes are not published to NuLevka's repository. Installing a future unmodified upstream release may replace the local updater fix. The downloaded Core Temp application remains in its own directory.

The status bar displays the foreground application's keyboard language (RU, EN and other ISO language codes). It polls every 400 ms and retains the last external application's language while an Orbit panel has focus. Clicking the indicator opens Windows language settings.

Halo Battery 2.1.1 is bundled offline with matching source and preserved licenses. Setup installs a separate per-user copy only when Halo is absent, seeds tray mode and status_file=true only for a new profile, and records the selected path. Orbit starts it when the Halo widget is enabled and no Halo process exists. Existing installs and profiles are preserved. ORBIT_SKIP_HALO=1 skips setup. VerifyOnly and TestFolder never install or launch Halo. Halo data is read from APPDATA to support redirected profiles.
