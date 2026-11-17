# Записує кілька секунд із мікрофона (WASAPI, спільний режим) і друкує рівень у дБ від повної
# шкали: середньоквадратичний (RMS) і піковий. Запис іде після Equalizer APO, тож видно, чи
# обробка мікрофона працює (порівняти рівень із пресетом і без). Нічого не грає й не змінює.
# Запуск: powershell -File tools\mic_measure.ps1 [-Seconds 5] [-Device "{guid}"]
# Без -Device — мікрофон за замовчуванням. -Raw — «сирий» потік (AUDCLNT_STREAMOPTIONS_RAW), як у
# програм, що обходять обробку Windows (Discord: «Bypass System Audio Input Processing»).
# Див. docs/sound-per-device-plan.md.
# -Category <n> — категорія потоку (AUDIO_STREAM_CATEGORY: 3 — дзвінки, як у месенджерів).
param([double]$Seconds = 5, [string]$Device = "", [switch]$Raw, [int]$Category = 0)

Add-Type -Language CSharp @"
using System;
using System.Threading;
using System.Runtime.InteropServices;

[ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IMMDeviceEnumerator {
    int EnumAudioEndpoints(int flow, int mask, out IntPtr devices);
    int GetDefaultAudioEndpoint(int flow, int role, out IMMDevice device);
    int GetDevice([MarshalAs(UnmanagedType.LPWStr)] string id, out IMMDevice device);
}
[ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IMMDevice {
    int Activate(ref Guid iid, int ctx, IntPtr p, [MarshalAs(UnmanagedType.IUnknown)] out object o);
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
// IAudioClient2: ті самі методи IAudioClient, далі ще три — лише заради SetClientProperties.
[ComImport, Guid("726778CD-F60A-4eda-82DE-E47610CD78AA"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioClient2 {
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
    int IsOffloadCapable(int category, out int capable);
    int SetClientProperties(IntPtr properties);
}
[ComImport, Guid("C8ADBD64-E71E-48a0-A4DE-185C395CD317"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioCaptureClient {
    int GetBuffer(out IntPtr data, out uint frames, out uint flags, out ulong pos, out ulong qpc);
    int ReleaseBuffer(uint frames);
    int GetNextPacketSize(out uint frames);
}
[ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class MMDeviceEnumerator {}

public static class MicMeter {
    public static string Run(double seconds, string guid, bool raw, int category) {
        var en = (IMMDeviceEnumerator)new MMDeviceEnumerator();
        IMMDevice dev;
        if (guid.Length == 0) Check(en.GetDefaultAudioEndpoint(1, 0, out dev));
        else Check(en.GetDevice("{0.0.1.00000000}." + guid, out dev));

        Guid iid = typeof(IAudioClient).GUID; object o;
        Check(dev.Activate(ref iid, 23, IntPtr.Zero, out o));
        var client = (IAudioClient)o;
        if (raw || category != 0) {
            // AudioClientProperties: cbSize, bIsOffload, eCategory, Options (1 — RAW) — до Initialize.
            IntPtr props = Marshal.AllocHGlobal(16);
            Marshal.WriteInt32(props, 0, 16); Marshal.WriteInt32(props, 4, 0);
            Marshal.WriteInt32(props, 8, category); Marshal.WriteInt32(props, 12, raw ? 1 : 0);
            Check(((IAudioClient2)o).SetClientProperties(props));
            Marshal.FreeHGlobal(props);
        }
        IntPtr fmt; Check(client.GetMixFormat(out fmt));
        int ch = Marshal.ReadInt16(fmt, 2), rate = Marshal.ReadInt32(fmt, 4), bits = Marshal.ReadInt16(fmt, 14);
        if (bits != 32) throw new Exception("mix format is not float32: " + bits);
        Check(client.Initialize(0, 0, 10000000, 0, fmt, IntPtr.Zero));
        Guid icc = typeof(IAudioCaptureClient).GUID;
        Check(client.GetService(ref icc, out o));
        var cap = (IAudioCaptureClient)o;

        double sum = 0, peak = 0; long n = 0;
        // Ще й рівень вище ~200 Гц (фільтр першого порядку на першому каналі): низькочастотний
        // гул і зрізи пресетів нижче 200 Гц на нього майже не впливають.
        double a = 1.0 / (1.0 + 2 * Math.PI * 200.0 / rate), px = 0, py = 0, hsum = 0; long hn = 0;
        // І вище ~1 кГц (три фільтри першого порядку підряд): форму спектра не вирівнює жодне
        // автопідсилення, тож видно, чи потік пройшов крізь еквалайзер.
        double b = 1.0 / (1.0 + 2 * Math.PI * 1000.0 / rate), ksum = 0;
        double[] kx = new double[3], ky = new double[3];
        var buf = new float[0];
        Check(client.Start());
        // Перші 0,3 с не рахуємо: після старту потоку буває клацання.
        DateTime skipUntil = DateTime.UtcNow.AddMilliseconds(300);
        DateTime end = skipUntil.AddSeconds(seconds);
        while (DateTime.UtcNow < end) {
            Thread.Sleep(10);
            uint packet; Check(cap.GetNextPacketSize(out packet));
            while (packet > 0) {
                IntPtr data; uint frames, flags; ulong pos, qpc;
                Check(cap.GetBuffer(out data, out frames, out flags, out pos, out qpc));
                int count = (int)frames * ch;
                if (buf.Length < count) buf = new float[count];
                bool silent = (flags & 2) != 0;
                if (!silent) Marshal.Copy(data, buf, 0, count);
                if (DateTime.UtcNow >= skipUntil) {
                    for (int i = 0; i < count; i++) {
                        double v = silent ? 0 : buf[i];
                        sum += v * v; n++;
                        if (Math.Abs(v) > peak) peak = Math.Abs(v);
                        if (i % ch == 0) {
                            py = a * (py + v - px); px = v;
                            hsum += py * py; hn++;
                            double u = v;
                            for (int s = 0; s < 3; s++) { double y = b * (ky[s] + u - kx[s]); kx[s] = u; ky[s] = y; u = y; }
                            ksum += u * u;
                        }
                    }
                }
                Check(cap.ReleaseBuffer(frames));
                Check(cap.GetNextPacketSize(out packet));
            }
        }
        client.Stop();
        double rms = n > 0 ? Math.Sqrt(sum / n) : 0;
        double high = hn > 0 ? Math.Sqrt(hsum / hn) : 0;
        double khz = hn > 0 ? Math.Sqrt(ksum / hn) : 0;
        return String.Format("format {0} Hz x{1}; RMS {2:F1} dBFS; above 200 Hz {3:F1} dBFS; above 1 kHz {5:F1} dBFS; peak {4:F1} dBFS",
            rate, ch, Db(rms), Db(high), Db(peak), Db(khz));
    }

    static double Db(double v) { return v > 0 ? 20 * Math.Log10(v) : -200; }
    static void Check(int hr) { if (hr < 0) Marshal.ThrowExceptionForHR(hr); }
}
"@

[MicMeter]::Run($Seconds, $Device, $Raw.IsPresent, $Category)
