# afk: tapa toda la pantalla con una capa casi transparente (se ve lo que hay detras, pero no se puede usar) y pide la clave para quitarla
# espera 3 s antes de bloquear, para dejar a la vista la ventana que se quiere ver de fondo; mientras esta activa hace un click cada 7 s sobre la propia capa,
# bloquea Win, Alt+Tab, Alt+Esc, Alt+F4 y Ctrl+Esc, y no deja dormir el equipo
# la clave no esta en este archivo: jotah pass guarda su hash (pbkdf2-sha256 con sal) en esta maquina y afk compara contra el
# no es seguridad de verdad: Ctrl+Alt+Supr siempre puede cerrarla
param([Parameter(Mandatory = $true)][string]$PassFile, [int]$Interval = 7, [int]$Delay = 3)

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
public static class Native {
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
  [DllImport("kernel32.dll")] public static extern uint SetThreadExecutionState(uint flags);
  [DllImport("user32.dll")] static extern IntPtr SetWindowsHookEx(int id, Proc fn, IntPtr module, uint thread);
  [DllImport("user32.dll")] static extern bool UnhookWindowsHookEx(IntPtr hook);
  [DllImport("user32.dll")] static extern IntPtr CallNextHookEx(IntPtr hook, int code, IntPtr w, IntPtr l);
  [DllImport("kernel32.dll")] static extern IntPtr GetModuleHandle(string name);
  [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
  delegate IntPtr Proc(int code, IntPtr w, IntPtr l);
  static Proc keep;
  static IntPtr hook = IntPtr.Zero;
  static IntPtr Filter(int code, IntPtr w, IntPtr l) {
    if (code >= 0) {
      int vk = Marshal.ReadInt32(l);
      bool alt = (Marshal.ReadInt32(l, 8) & 0x20) != 0;
      bool ctrl = (GetAsyncKeyState(0x11) & 0x8000) != 0;
      if (vk == 0x5B || vk == 0x5C || (alt && (vk == 0x09 || vk == 0x1B || vk == 0x73)) || (ctrl && vk == 0x1B)) return (IntPtr)1;
    }
    return CallNextHookEx(hook, code, w, l);
  }
  public static void BlockKeys() {
    keep = Filter;
    using (Process p = Process.GetCurrentProcess())
    using (ProcessModule m = p.MainModule)
      hook = SetWindowsHookEx(13, keep, GetModuleHandle(m.ModuleName), 0);
  }
  public static void AllowKeys() {
    if (hook != IntPtr.Zero) UnhookWindowsHookEx(hook);
    hook = IntPtr.Zero;
  }
}
'@

$ErrorActionPreference = "Stop"
try {
  $record = Get-Content -Raw -LiteralPath $PassFile | ConvertFrom-Json
  $salt = [Convert]::FromBase64String($record.salt)
  $expected = [Convert]::FromBase64String($record.hash)
  $iterations = [int]$record.iterations
  if ($record.algorithm -ne "pbkdf2-sha256" -or $iterations -le 0 -or $expected.Length -eq 0) { throw "formato desconocido" }
} catch {
  Write-Host "no se pudo leer la contrasena de $PassFile ($($_.Exception.Message)): corre jotah pass"
  exit 1
}
$ErrorActionPreference = "Continue"

# mismo calculo que jotah pass (pbkdf2-sha256, utf-8); compara todos los bytes sin cortar en el primero distinto
function Test-Password([string]$text) {
  $kdf = [System.Security.Cryptography.Rfc2898DeriveBytes]::new($text, $salt, $iterations, [System.Security.Cryptography.HashAlgorithmName]::SHA256)
  try { $actual = $kdf.GetBytes($expected.Length) } finally { $kdf.Dispose() }
  $diff = 0
  for ($i = 0; $i -lt $expected.Length; $i++) { $diff = $diff -bor ($expected[$i] -bxor $actual[$i]) }
  return $diff -eq 0
}

$script:unlocked = $false

Write-Host "afk empieza en $Delay s: deja a la vista lo que quieres ver de fondo"
Start-Sleep -Seconds $Delay

# la capa cubre todas las pantallas; con opacidad baja se ve lo de atras pero recibe los clicks, asi que nada de abajo se puede usar
$shield = New-Object Windows.Forms.Form
$shield.FormBorderStyle = "None"
$shield.StartPosition = "Manual"
$shield.Bounds = [Windows.Forms.SystemInformation]::VirtualScreen
$shield.BackColor = [Drawing.Color]::Black
$shield.Opacity = 0.25
$shield.TopMost = $true
$shield.ShowInTaskbar = $false

# el popup solo dice "password" y tiene el boton "enter"; es chico y va arriba al centro de la pantalla principal, sin barra de titulo
# al ser hijo de la capa siempre queda por encima de ella
$main = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$panel = New-Object Windows.Forms.Form
$panel.FormBorderStyle = "None"
$panel.ClientSize = New-Object Drawing.Size(230, 58)
$panel.StartPosition = "Manual"
$panel.Location = New-Object Drawing.Point(($main.Left + [int](($main.Width - 230) / 2)), ($main.Top + 12))
$panel.BackColor = [Drawing.SystemColors]::Control
$panel.TopMost = $true
$panel.ShowInTaskbar = $false

$label = New-Object Windows.Forms.Label
$label.Text = "password"
$label.SetBounds(10, 6, 200, 16)

$box = New-Object Windows.Forms.TextBox
$box.UseSystemPasswordChar = $true
$box.SetBounds(10, 26, 150, 22)

$button = New-Object Windows.Forms.Button
$button.Text = "enter"
$button.SetBounds(168, 24, 52, 25)

$panel.Controls.AddRange(@($label, $box, $button))
$panel.AcceptButton = $button

$button.Add_Click({
  if ($box.Text.Length -gt 0 -and (Test-Password $box.Text)) {
    $script:unlocked = $true
    $panel.Close()
    $shield.Close()
  } else {
    # alarma aguda (tres pares de pitidos, 2000 y 1000 Hz) para espantar a quien se equivoque; el volumen es el del equipo
    foreach ($i in 1..3) {
      [Console]::Beep(2000, 150)
      [Console]::Beep(1000, 150)
    }
    $box.Clear()
    $box.Focus() | Out-Null
  }
})

# sin la clave nada se cierra (Alt+F4 incluido); un apagado de Windows si pasa
$closing = {
  param($sender, $e)
  if (-not $script:unlocked -and $e.CloseReason -ne "WindowsShutDown") { $e.Cancel = $true }
}
$shield.Add_FormClosing($closing)
$panel.Add_FormClosing($closing)

# click sobre la propia capa (arriba a la izquierda, lejos del popup): nunca cae sobre otra app
function Click-Self {
  $point = $shield.PointToScreen((New-Object Drawing.Point(50, 50)))
  [Native]::SetCursorPos($point.X, $point.Y) | Out-Null
  [Native]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero)
  [Native]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
}

$timer = New-Object Windows.Forms.Timer
$timer.Interval = $Interval * 1000
$timer.Add_Tick({ Click-Self })

# el click activa la capa y la caja de la clave pierde el foco: cada 300 ms se le devuelve al popup, para poder escribir
$focus = New-Object Windows.Forms.Timer
$focus.Interval = 300
$focus.Add_Tick({
  if (-not $panel.ContainsFocus) {
    $panel.Activate()
    $box.Focus() | Out-Null
  }
})

$shield.Add_Shown({
  try {
    [Native]::BlockKeys()
    # ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED: el equipo y la pantalla no se duermen mientras corre
    [Native]::SetThreadExecutionState([uint32]2147483651) | Out-Null
    $panel.Show($shield)
    Click-Self
    $timer.Start()
    $focus.Start()
  } catch {
    Write-Host "error: $($_.Exception.Message)"
  }
})

try {
  [Windows.Forms.Application]::Run($shield)
} finally {
  $timer.Stop()
  $focus.Stop()
  [Native]::AllowKeys()
  [Native]::SetThreadExecutionState([uint32]2147483648) | Out-Null
}
