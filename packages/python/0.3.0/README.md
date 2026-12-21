# PrediQ 0.3.0 developer preview for Python

[Download the Windows x64 wheel](prediq-0.3.0-py3-none-win_amd64.whl?raw=true) · [Quick start](../../../docs/getting-started.md#python-quick-start) · [Native adapters](../../../docs/native-interop.md)

Use 64-bit Python 3.12 or later. The wheel bundles the native Rust runtime. Run from the download directory in your project environment.

```powershell
python -m pip install "./prediq-0.3.0-py3-none-win_amd64.whl"
python -c "from importlib.metadata import version; print(version('prediq'))"
```

This download was updated on 2026-12-20 with [shadow root and frame steps](../../../docs/browser-automation.md#shadow-roots-and-frames). The version number is unchanged, so pip keeps an earlier 0.3.0 unless you replace it.

```powershell
python -m pip install --force-reinstall --no-deps "./prediq-0.3.0-py3-none-win_amd64.whl"
```

For an existing automation project, choose the extras you need. Each command also installs the core engine.

```powershell
python -m pip install "./prediq-0.3.0-py3-none-win_amd64.whl[selenium]"
python -m pip install "./prediq-0.3.0-py3-none-win_amd64.whl[playwright]"
python -m pip install "./prediq-0.3.0-py3-none-win_amd64.whl[windows]"
```

Optional dependencies may require internet access. Install your browser separately. The [Windows UI Automation preview](../../../docs/windows-validation.md) uses comtypes. Keep native references on the worker.

## SHA-256

Compare the output of `Get-FileHash .\prediq-0.3.0-py3-none-win_amd64.whl -Algorithm SHA256` with this value.

```text
EC71D118C81069315DD6237C1C00728B002F7E1A70597FD1ACAC381FB4897183
```
