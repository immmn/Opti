# Тихо грає набір тонів на пристрій за замовчуванням (WASAPI) і водночас записує його вихід
# (loopback). Друкує рівень кожного тону в дБ відносно поданого: loopback бачить обробку
# Equalizer APO, тож видно, який пресет справді грає. Запуск: powershell -File tools\apo_measure.ps1
# (Windows PowerShell 5.1). Див. docs/sound-per-device-plan.md, розділ 9.
param([double]$Seconds = 2.5, [switch]$NoPlay)

Add-Type -Language CSharp @"
using System;
using System.Threading;
using System.Collections.Generic;
using System.Runtime.InteropServices;

[ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IMMDeviceEnumerator {
    int EnumAudioEndpoints(int flow, int mask, out IntPtr devices);
    int GetDefaultAudioEndpoint(int flow, int role, out IMMDevice device);
}
[ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IMMDevice {
    int Activate(ref Guid iid, int ctx, IntPtr p, [MarshalAs(UnmanagedType.IUnknown)] out object o);
    int OpenPropertyStore(int access, out IntPtr store);
    int GetId([MarshalAs(UnmanagedType.LPWStr)] out string id);
}
[ComImport, Guid("1CB9AD4C-DBFA-4c32-B178-C2F568A703B2"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioClient {
    int Initialize(int share, int flags, long buffer, long period, IntPtr format, IntPtr session);
    int GetBufferSize(out uint frames);
    int GetStreamLatency(out long l);
    int GetCurrentPadding(out uint p);
    int IsFormatSupported(int share, IntPtr f, out IntPtr closest);
    int GetMixFormat(out IntPtr format);
    int GetDevicePeriod(out long d, out long m);
    int Start();
    int Stop();
    int Reset();
    int SetEventHandle(IntPtr h);
    int GetService(ref Guid iid, [MarshalAs(UnmanagedType.IUnknown)] out object o);
}
[ComImport, Guid("C8ADBD64-E71E-48a0-A4DE-185C395CD317"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioCaptureClient {
    int GetBuffer(out IntPtr data, out uint frames, out uint flags, out ulong pos, out ulong qpc);
    int ReleaseBuffer(uint frames);
    int GetNextPacketSize(out uint frames);
}
[ComImport, Guid("F294ACFC-3146-4483-A7BF-ADDCA7C260E2"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioRenderClient {
    int GetBuffer(uint frames, out IntPtr data);
    int ReleaseBuffer(uint frames, uint flags);
}
[ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class MMDeviceEnumerator {}

public static class Meter {
    public static readonly double[] Freqs = { 50, 100, 150, 300, 1000, 3000, 6000, 10000, 14000 };
    const double Amp = 0.004;

    static IAudioClient Client(IMMDevice dev) {
        Guid iid = typeof(IAudioClient).GUID; object o;
        Check(dev.Activate(ref iid, 23, IntPtr.Zero, out o));
        return (IAudioClient)o;
    }

    public static string Run(double seconds, bool play) {
        var en = (IMMDeviceEnumerator)new MMDeviceEnumerator();
        IMMDevice dev; Check(en.GetDefaultAudioEndpoint(0, 0, out dev));
        string id; dev.GetId(out id);

        var capClient = Client(dev);
        IntPtr fmt; Check(capClient.GetMixFormat(out fmt));
        int ch = Marshal.ReadInt16(fmt, 2), rate = Marshal.ReadInt32(fmt, 4), bits = Marshal.ReadInt16(fmt, 14);
        if (bits != 32) throw new Exception("mix format is not float32: " + bits);
        Check(capClient.Initialize(0, 0x00020000, 10000000, 0, fmt, IntPtr.Zero));
        Guid icc = typeof(IAudioCaptureClient).GUID; object o;
        Check(capClient.GetService(ref icc, out o));
        var cap = (IAudioCaptureClient)o;

        var renClient = Client(dev);
        Check(renClient.Initialize(0, 0, 5000000, 0, fmt, IntPtr.Zero));
        uint renSize; Check(renClient.GetBufferSize(out renSize));
        Guid irc = typeof(IAudioRenderClient).GUID;
        Check(renClient.GetService(ref irc, out o));
        var ren = (IAudioRenderClient)o;

        long t = 0;
        Action feed = () => {
            uint pad; renClient.GetCurrentPadding(out pad);
            uint n = renSize - pad;
            if (n == 0) return;
            IntPtr data; Check(ren.GetBuffer(n, out data));
            var buf = new float[n * ch];
            for (int i = 0; i < n; i++, t++) {
                double s = 0;
                if (play) foreach (var f in Freqs) s += Amp * Math.Sin(2 * Math.PI * f * t / rate);
                for (int c = 0; c < ch; c++) buf[i * ch + c] = (float)s;
            }
            Marshal.Copy(buf, 0, data, buf.Length);
            Check(ren.ReleaseBuffer(n, 0));
        };

        var samples = new List<float>(); int first = -1;
        feed();
        Check(capClient.Start());
        Check(renClient.Start());
        var start = DateTime.Now;
        while ((DateTime.Now - start).TotalSeconds < seconds) {
            Thread.Sleep(10);
            feed();
            uint packet; cap.GetNextPacketSize(out packet);
            while (packet > 0) {
                IntPtr data; uint frames, flags; ulong a, b;
                Check(cap.GetBuffer(out data, out frames, out flags, out a, out b));
                var buf = new float[frames * ch];
                if ((flags & 2) == 0) Marshal.Copy(data, buf, 0, buf.Length);
                for (int i = 0; i < frames; i++) { float v = buf[i * ch]; if (first < 0 && Math.Abs(v) > 1e-5) first = samples.Count; samples.Add(v); }
                cap.ReleaseBuffer(frames);
                cap.GetNextPacketSize(out packet);
            }
        }
        renClient.Stop();
        capClient.Stop();

        // Одна секунда після початку звучання (перехідні процеси фільтрів уже минули).
        int skip = Math.Max(first, 0) + rate / 4, len = Math.Min(rate, samples.Count - skip - rate / 8);
        var parts = new List<string>();
        foreach (var f in Freqs) {
            double re = 0, im = 0;
            for (int i = 0; len > 0 && i < len; i++) {
                double win = 0.5 - 0.5 * Math.Cos(2 * Math.PI * i / (len - 1));
                double x = samples[skip + i] * win, ph = 2 * Math.PI * f * i / rate;
                re += x * Math.Cos(ph); im -= x * Math.Sin(ph);
            }
            double amp = len > 0 ? 2 * Math.Sqrt(re * re + im * im) / (len * 0.5) : 0;
            parts.Add(string.Format(System.Globalization.CultureInfo.InvariantCulture, "\"{0}\":{1:F2}", f, 20 * Math.Log10(Math.Max(amp, 1e-9) / Amp)));
        }
        return "{\"device\":\"" + id + "\",\"first\":" + first + ",\"total\":" + samples.Count + ",\"rate\":" + rate + ",\"levels\":{" + string.Join(",", parts) + "}}";
    }

    static void Check(int hr) { if (hr < 0) Marshal.ThrowExceptionForHR(hr); }
}
"@

[Meter]::Run($Seconds, -not $NoPlay)
