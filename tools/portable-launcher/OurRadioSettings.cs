using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Security.Cryptography;
using System.Text;
using System.Threading;

internal sealed class OurRadioSettings
{
    private const string DefaultName = "个人电台";
    private readonly string profile;
    private readonly string file;
    private bool savedEnabled;
    private string savedName;
    private string savedMusic;

    internal bool Enabled { get; set; }
    internal string StationName { get; set; }
    internal string MusicDirectory { get; set; }

    private OurRadioSettings(string stateDirectory)
    {
        profile = LauncherFiles.AbsoluteDirectory(stateDirectory);
        file = Path.Combine(profile, "our-radio.ini");
        StationName = DefaultName;
        MusicDirectory = Path.Combine(profile, "CustomRadio");
    }

    internal static OurRadioSettings Load(string stateDirectory)
    {
        var radio = new OurRadioSettings(stateDirectory);
        if (File.Exists(radio.file))
        {
            foreach (string line in File.ReadAllLines(radio.file, Encoding.UTF8))
            {
                int at = line.IndexOf('=');
                if (at < 1) continue;
                string key = line.Substring(0, at).Trim().ToLowerInvariant();
                string value = line.Substring(at + 1).Trim();
                switch (key)
                {
                    case "enabled": radio.Enabled = value == "1"; break;
                    case "station_name": radio.StationName = value; break;
                    case "music_dir": if (value.Length != 0) radio.MusicDirectory = value; break;
                }
            }
        }
        radio.SetDefaults();
        radio.TakeSnapshot();
        return radio;
    }

    internal void Save()
    {
        if (Enabled || StationName != savedName || MusicDirectory != savedMusic) Normalize();
        else SetDefaults();
        string key;
        using (var sha = SHA256.Create())
            key = BitConverter.ToString(sha.ComputeHash(Encoding.UTF8.GetBytes(file.ToUpperInvariant()))).Replace("-", "");
        using (var mutex = new Mutex(false, @"Local\LarpLauncher.RadioSettings." + key))
        {
            try { mutex.WaitOne(); }
            catch (AbandonedMutexException) { }
            try
            {
                var disk = Load(profile);
                bool enabled = Merge(savedEnabled, Enabled, disk.Enabled);
                string name = Merge(savedName, StationName, disk.StationName);
                string music = Merge(savedMusic, MusicDirectory, disk.MusicDirectory);
                var lines = new List<string> {
                    "enabled=" + (enabled ? "1" : "0"), "station_name=" + name, "music_dir=" + music
                };
                if (File.Exists(file))
                {
                    foreach (string line in File.ReadAllLines(file, Encoding.UTF8))
                    {
                        int at = line.IndexOf('=');
                        string existingKey = at < 0 ? "" : line.Substring(0, at).Trim().ToLowerInvariant();
                        if (existingKey != "enabled" && existingKey != "station_name" && existingKey != "music_dir")
                            lines.Add(line);
                    }
                }
                LauncherFiles.WriteText(file, String.Join("\n", lines) + "\n");
                Enabled = enabled;
                StationName = name;
                MusicDirectory = music;
                TakeSnapshot();
            }
            finally { mutex.ReleaseMutex(); }
        }
    }

    internal void ApplyTo(ProcessStartInfo launch)
    {
        launch.EnvironmentVariables.Remove("OUR_RADIO_MUSIC_DIR");
        launch.EnvironmentVariables.Remove("OUR_RADIO_STATION_NAME");
        if (Enabled && StandaloneRuntime.HasBundledRadio)
        {
            Normalize();
            launch.EnvironmentVariables["OUR_RADIO_MUSIC_DIR"] = MusicDirectory;
            launch.EnvironmentVariables["OUR_RADIO_STATION_NAME"] = StationName;
        }
    }

    private static T Merge<T>(T saved, T requested, T current)
    {
        var comparer = EqualityComparer<T>.Default;
        if (comparer.Equals(saved, requested)) return current;
        if (!comparer.Equals(saved, current) && !comparer.Equals(current, requested))
            throw new IOException("另一窗口已修改同一项电台设置，请重新打开设置页。");
        return requested;
    }

    private void SetDefaults()
    {
        StationName = String.IsNullOrWhiteSpace(StationName) ? DefaultName : StationName.Trim();
        MusicDirectory = String.IsNullOrWhiteSpace(MusicDirectory)
            ? Path.Combine(profile, "CustomRadio") : MusicDirectory.Trim();
    }

    private void Normalize()
    {
        SetDefaults();
        if (Array.Exists(StationName.ToCharArray(), Char.IsControl))
            throw new InvalidDataException("电台名称须为一行文字。");
        if (StationName.Length > 503 || Encoding.UTF8.GetByteCount(StationName) > 1007)
            throw new InvalidDataException("电台名称过长，请缩短后保存。");
        MusicDirectory = LauncherFiles.AbsoluteDirectory(MusicDirectory);
    }

    private void TakeSnapshot()
    {
        savedEnabled = Enabled;
        savedName = StationName;
        savedMusic = MusicDirectory;
    }
}
