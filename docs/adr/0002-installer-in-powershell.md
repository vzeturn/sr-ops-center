# ADR-0002: the installer is a PowerShell script

**State:** accepted, 2026-12-29

**Question.** The product is written in Rust. Should the installer for Windows Server with IIS be an MSI, a program of our own, or a script?

**Decision.** A zip file with the programs and two scripts, `install.ps1` and `uninstall.ps1`. Only the files in `install/` may be PowerShell.

**Why**
- It runs with administrator rights on a server that has other sites. The administrator can read every step before starting it, and `-Check` shows what is missing without a change.
- Nearly every step calls a tool of Windows itself (`appcmd`, `sc`, `icacls`). A program would only wrap them.
- An own program without a code-signing certificate is stopped or distrusted by Windows; a script can be signed by the company that uses it.
- An MSI has to do the IIS steps in custom actions, which are harder to read and to undo.

**Price.** No entry in "Apps & features"; the version stands in `version.txt` and on the settings page. An MSI can be added later around the same steps.

**Proof.** The workflow `windows` installs, updates, goes back and removes on a real IIS beside another site.
