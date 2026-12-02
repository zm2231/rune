// comment-checker-disable-file
using System;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

public static class W130Observer {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr h, out int pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool IsWindow(IntPtr h);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint f);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] static extern int GetSystemMetrics(int i);
  [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] static extern IntPtr SendMessageTimeout(IntPtr h, uint msg, IntPtr w, IntPtr l, uint flags, uint timeout, out IntPtr result);
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out int v, int n);

  const uint NOSIZE = 0x1, NOZORDER = 0x4, NOACTIVATE = 0x10, ASYNC = 0x4000;
  // Main window: mostly off screen to the left, so it never covers the second window.
  const int MAIN_X = -1200, MAIN_Y = 0;
  // Second window, and where the resize moves its top-left (growing it by the difference, so the
  // exposed strips are on the top and left, on screen, clear of the main window).
  const int SECOND_X = 400, SECOND_Y = 200, GROWN_X = 160, GROWN_Y = 40;

  static IntPtr Find(int pid, string title) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => {
      int p; GetWindowThreadProcessId(h, out p);
      if (p != pid) return true;
      var sb = new StringBuilder(256); GetWindowText(h, sb, 256);
      if (sb.ToString() == title) { found = h; return false; }
      return true;
    }, IntPtr.Zero);
    return found;
  }

  // Classifies screen pixels x0..x1, y0..y1 on a 64x40 grid.
  static string Classify(int x0, int y0, int x1, int y1) {
    x0 = Math.Max(x0, 0); y0 = Math.Max(y0, 0);
    x1 = Math.Min(x1, GetSystemMetrics(0)); y1 = Math.Min(y1, GetSystemMetrics(1));
    int w = x1 - x0, h = y1 - y0;
    if (w < 8 || h < 8) return "empty";
    using (var bmp = new Bitmap(w, h, PixelFormat.Format32bppArgb))
    using (var g = Graphics.FromImage(bmp)) {
      g.CopyFromScreen(x0, y0, 0, 0, new Size(w, h));
      int n = 0, white = 0; double sum = 0, sum2 = 0; long rs = 0, gs = 0, bs = 0;
      for (int j = 0; j < 40; j++) for (int i = 0; i < 64; i++) {
        var c = bmp.GetPixel(i * (w - 1) / 63, j * (h - 1) / 39);
        double lum = (c.R + c.G + c.B) / 3.0;
        n++; sum += lum; sum2 += lum * lum; rs += c.R; gs += c.G; bs += c.B;
        if (Math.Min(c.R, Math.Min(c.G, c.B)) >= 250) white++;
      }
      double mean = sum / n, sd = Math.Sqrt(Math.Max(0, sum2 / n - mean * mean)), wf = (double)white / n;
      string kind = sd < 8 ? (wf > 0.9 ? "WHITE" : "plain") : (wf > 0.3 ? "PART-WHITE" : "drawn");
      string rgb = kind == "plain" || kind == "WHITE" ? string.Format(" rgb({0},{1},{2})", rs / n, gs / n, bs / n) : "";
      return string.Format("{0}{1} (mean {2:F0} sd {3:F0} white {4:F2})", kind, rgb, mean, sd, wf);
    }
  }

  // Times a WM_NULL round trip to each window every ~10 ms on a thread of its own: the window's
  // UI thread answers only between its event-loop turns, so a long answer is a blocked UI thread,
  // not one with nothing to log. Logs every answer over 50 ms and, at the end, the longest.
  static void Ping(IntPtr[] handles, string[] titles, DateTime start, StreamWriter o, Func<bool> stop) {
    var sw = Stopwatch.StartNew();
    double longest = 0, longestAt = 0; int pings = 0;
    while (!stop()) {
      for (int k = 0; k < 2; k++) {
        IntPtr h = handles[k];
        if (h == IntPtr.Zero) continue;
        double at = (DateTime.Now - start).TotalSeconds, t0 = sw.Elapsed.TotalMilliseconds;
        IntPtr r; IntPtr ok = SendMessageTimeout(h, 0, IntPtr.Zero, IntPtr.Zero, 0, 15000, out r);
        double ms = sw.Elapsed.TotalMilliseconds - t0;
        pings++;
        if (ms > longest) { longest = ms; longestAt = at; }
        if (ms > 50 || ok == IntPtr.Zero) lock (o) o.WriteLine("{0:F3}s [{1}] ui thread answered after {2:F0} ms{3}", at, titles[k], ms, ok == IntPtr.Zero ? " (no answer)" : "");
      }
      System.Threading.Thread.Sleep(10);
    }
    lock (o) o.WriteLine("ui thread: {0} pings, longest answer {1:F0} ms, asked at {2:F3}s", pings, longest, longestAt);
  }

  static string Key(string cls) { int i = cls.IndexOf(" ("); return i < 0 ? cls : cls.Substring(0, i); }

  // Samples windows "Rune Lab" and "Rune Lab 2" of process `pid` until `seconds` after the
  // process started; one line per change of a window's visibility, cloak or pixel class. For the
  // second window it classifies the whole client area and, separately, a 200x120 px corner at its
  // top-left (the area the resize exposes). `resizeAt` > 0 grows the second window up and left at
  // that many seconds after the start.
  public static void Run(int pid, double seconds, double resizeAt, string outPath) {
    SetProcessDPIAware();
    var start = Process.GetProcessById(pid).StartTime;
    string[] titles = { "Rune Lab", "Rune Lab 2" };
    var last = new string[2];
    var handles = new IntPtr[2];
    bool resized = resizeAt <= 0;
    using (var o = new StreamWriter(outPath)) {
      o.AutoFlush = true;
      bool done = false;
      var pinger = new System.Threading.Thread(() => Ping(handles, titles, start, o, () => System.Threading.Volatile.Read(ref done)));
      pinger.IsBackground = true;
      pinger.Start();
      while (true) {
        double t = (DateTime.Now - start).TotalSeconds;
        if (t > seconds) break;
        for (int k = 0; k < 2; k++) {
          if (handles[k] != IntPtr.Zero && !IsWindow(handles[k])) { lock (o) o.WriteLine("{0:F3}s [{1}] destroyed", t, titles[k]); handles[k] = IntPtr.Zero; last[k] = null; }
          if (handles[k] == IntPtr.Zero) {
            handles[k] = Find(pid, titles[k]);
            if (handles[k] == IntPtr.Zero) continue;
            SetWindowPos(handles[k], IntPtr.Zero, k == 0 ? MAIN_X : SECOND_X, k == 0 ? MAIN_Y : SECOND_Y, 0, 0, NOSIZE | NOZORDER | NOACTIVATE);
            lock (o) o.WriteLine("{0:F3}s [{1}] found 0x{2:x}, placed", t, titles[k], handles[k].ToInt64());
          }
          IntPtr hw = handles[k];
          int cloaked; DwmGetWindowAttribute(hw, 14, out cloaked, 4);
          bool vis = IsWindowVisible(hw);
          string cls = "-", corner = "";
          if (vis && cloaked == 0) {
            RECT r; GetClientRect(hw, out r);
            var p = new POINT(); ClientToScreen(hw, ref p);
            int x0 = p.X + 12, y0 = p.Y + 12, x1 = p.X + r.R - 12, y1 = p.Y + r.B - 12;
            if (k == 0) { x1 = Math.Min(x1, GROWN_X - 4); }
            cls = Classify(x0, y0, x1, y1);
            if (k == 1) corner = " corner " + Classify(x0, y0, x0 + 200, y0 + 120);
          }
          string line = string.Format("visible={0} cloaked={1} {2}{3}", vis ? 1 : 0, cloaked, cls, corner);
          string key = string.Format("{0}{1}{2}|{3}", vis ? 1 : 0, cloaked, Key(cls), Key(corner));
          if (key != last[k]) { lock (o) o.WriteLine("{0:F3}s [{1}] {2}", t, titles[k], line); last[k] = key; }
        }
        if (!resized && t >= resizeAt && handles[1] != IntPtr.Zero) {
          RECT wr; GetWindowRect(handles[1], out wr);
          SetWindowPos(handles[1], IntPtr.Zero, GROWN_X, GROWN_Y, wr.R - wr.L + (wr.L - GROWN_X), wr.B - wr.T + (wr.T - GROWN_Y), NOZORDER | NOACTIVATE | ASYNC);
          lock (o) o.WriteLine("{0:F3}s resize posted to [Rune Lab 2], up and left by ({1},{2})", (DateTime.Now - start).TotalSeconds, wr.L - GROWN_X, wr.T - GROWN_Y);
          resized = true;
          last[1] = null;
        }
        System.Threading.Thread.Sleep(5);
      }
      System.Threading.Volatile.Write(ref done, true);
      pinger.Join(20000);
    }
  }
}
