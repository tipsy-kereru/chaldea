param([Parameter(Mandatory)][ValidateRange(1, 2147483647)][int]$BrowserPid)

$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using Microsoft.Win32.SafeHandles;

public sealed class FocusObserver {
    const uint Foreground = 0x0003, DesktopSwitch = 0x0020, Focus = 0x8005;
    const uint OutOfContext = 0, Synchronize = 0x100000, WaitTimeout = 258;
    const uint AllInput = 0x04ff, InputAvailable = 4, Remove = 1, Quit = 0x12;
    const int InputDesktop = 6; // UOI_IO on the hook thread's desktop

    [StructLayout(LayoutKind.Sequential)]
    struct Point { public int x, y; }
    [StructLayout(LayoutKind.Sequential)]
    struct Message {
        public IntPtr hwnd;
        public uint message;
        public UIntPtr wParam;
        public IntPtr lParam;
        public uint time;
        public Point pt;
        public uint reserved;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct GuiThreadInfo {
        public int size, flags;
        public IntPtr active, focus, capture, menuOwner, moveSize, caret;
        public int left, top, right, bottom;
    }
    delegate void WinEvent(IntPtr hook, uint kind, IntPtr hwnd, int obj, int child, uint thread, uint time);
    [DllImport("user32")] static extern IntPtr SetWinEventHook(uint min, uint max, IntPtr module, WinEvent callback, uint pid, uint thread, uint flags);
    [DllImport("user32")] static extern bool UnhookWinEvent(IntPtr hook);
    [DllImport("user32")] static extern bool PeekMessageW(out Message message, IntPtr hwnd, uint min, uint max, uint remove);
    [DllImport("user32")] static extern IntPtr DispatchMessageW(ref Message message);
    [DllImport("user32")] static extern uint MsgWaitForMultipleObjectsEx(uint count, IntPtr handles, uint ms, uint mask, uint flags);
    [DllImport("user32")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32")] static extern bool GetGUIThreadInfo(uint thread, ref GuiThreadInfo info);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32")] static extern bool GetCursorPos(out Point point);
    [DllImport("user32")] static extern IntPtr GetThreadDesktop(uint thread);
    [DllImport("user32")] static extern bool GetUserObjectInformationW(IntPtr desktop, int index, out int value, int size, out int needed);
    [DllImport("kernel32")] static extern uint GetCurrentThreadId();
    [DllImport("kernel32")] static extern SafeWaitHandle OpenProcess(uint access, bool inherit, uint pid);
    [DllImport("kernel32")] static extern uint WaitForSingleObject(SafeWaitHandle handle, uint ms);

    readonly uint pid;
    bool reliable = true, stolen;
    int samples, pointerChanges, focusChanges, desktopChanges, activations, objectFocus;
    Point pointer;
    (uint app, IntPtr window, IntPtr active, IntPtr focus) last;

    public FocusObserver(uint browserPid) { pid = browserPid; }

    // PID-filtered foreground notifications survive a quick restore. A hidden
    // Chrome widget can report accessibility focus without gaining desktop input.
    void OnEvent(IntPtr hook, uint kind, IntPtr hwnd, int obj, int child, uint thread, uint time) {
        if (kind == DesktopSwitch) {
            desktopChanges++;
            reliable = false;
        } else if (kind == Foreground) {
            activations++;
            stolen = true;
        } else if (kind == Focus) {
            objectFocus++;
            Owner(GetForegroundWindow());
        }
    }

    uint Owner(IntPtr hwnd) {
        if (hwnd == IntPtr.Zero) return 0; // A window can have no focused child.
        if (GetWindowThreadProcessId(hwnd, out uint owner) == 0) reliable = false;
        stolen |= owner == pid;
        return owner;
    }

    void Sample(SafeWaitHandle process, IntPtr desktop) {
        reliable &= !process.IsInvalid && WaitForSingleObject(process, 0) == WaitTimeout;
        if (!GetUserObjectInformationW(desktop, InputDesktop, out int input, sizeof(int), out _)) {
            reliable = false;
        } else if (input == 0) {
            reliable = false;
            if (desktopChanges == 0) desktopChanges++;
        }

        IntPtr window = GetForegroundWindow();
        uint app = Owner(window);
        var gui = new GuiThreadInfo { size = Marshal.SizeOf<GuiThreadInfo>() };
        bool observed = GetGUIThreadInfo(0, ref gui);
        if (gui.active != window) Owner(gui.active);
        if (gui.focus != window && gui.focus != gui.active) Owner(gui.focus);
        if (!GetCursorPos(out Point point) || !observed || app == 0) {
            reliable = false;
            return;
        }
        var current = (app, window, gui.active, gui.focus);
        if (samples != 0) {
            if (pointer.x != point.x || pointer.y != point.y) pointerChanges++;
            if (last != current) focusChanges++;
        }
        last = current;
        pointer = point;
        samples++;
    }

    void Report() {
        Console.WriteLine(FormattableString.Invariant(
            $"{{\"reliable\":{(reliable ? "true" : "false")},\"stolen\":{(stolen ? "true" : "false")},\"samples\":{samples},\"pointerChanges\":{pointerChanges},\"focusChanges\":{focusChanges},\"desktopChanges\":{desktopChanges},\"activations\":{activations},\"objectFocus\":{objectFocus}}}"));
    }

    void Pump() {
        while (PeekMessageW(out Message message, IntPtr.Zero, 0, 0, Remove)) {
            if (message.message == Quit) { reliable = false; return; }
            DispatchMessageW(ref message);
        }
    }

    public void Run() {
        using var process = OpenProcess(Synchronize, false, pid);
        IntPtr desktop = GetThreadDesktop(GetCurrentThreadId()); // borrowed, never switch it
        WinEvent callback = OnEvent;
        IntPtr[] hooks = new IntPtr[3];
        var clock = Stopwatch.StartNew();
        var stop = Task.Run(() => Console.ReadLine());
        try {
            hooks[0] = SetWinEventHook(Foreground, Foreground, IntPtr.Zero, callback, pid, 0, OutOfContext);
            hooks[1] = SetWinEventHook(Focus, Focus, IntPtr.Zero, callback, pid, 0, OutOfContext);
            hooks[2] = SetWinEventHook(DesktopSwitch, DesktopSwitch, IntPtr.Zero, callback, 0, 0, OutOfContext);
            reliable &= Array.IndexOf(hooks, IntPtr.Zero) < 0;
            Pump();
            do {
                Sample(process, desktop);
                Report();
                bool reported = stolen;
                long next = clock.ElapsedMilliseconds + 100;
                while (reliable && reported == stolen && !stop.IsCompleted) {
                    long remaining = next - clock.ElapsedMilliseconds;
                    if (remaining <= 0) break;
                    if (MsgWaitForMultipleObjectsEx(0, IntPtr.Zero, (uint)remaining, AllInput, InputAvailable) == uint.MaxValue)
                        reliable = false;
                    Pump();
                }
            } while (reliable && !stop.IsCompleted && clock.ElapsedMilliseconds < 90000);
            reliable &= stop.IsCompletedSuccessfully;
            Sample(process, desktop);
            Pump();
        } finally {
            foreach (IntPtr hook in hooks)
                if (hook != IntPtr.Zero) reliable &= UnhookWinEvent(hook);
            GC.KeepAlive(callback);
        }
        Report();
    }
}
'@

[FocusObserver]::new($BrowserPid).Run()
