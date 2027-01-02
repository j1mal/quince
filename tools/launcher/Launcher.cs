// Quince Launcher: pick a modpack, press Play. Starts the pack's server on this PC and joins it with Quince.
// Put it beside the folders Quince, survival-server and play-servers. Build: build.cmd <out-file>. "/play create" starts a pack at once.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Net.NetworkInformation;
using System.Text.RegularExpressions;
using System.Windows.Forms;

class Pack {
    public string Key, Name, About, Folder, Mods, Args, World; public int Port;
    public override string ToString() { return Name; }
}

class Launcher : Form {
    const string Todo = "https://github.com/j1mal/quince/blob/main/docs/OWNER-TODO.md";
    static readonly string Here = AppDomain.CurrentDomain.BaseDirectory;
    static readonly string Java = @"C:\Program Files\Eclipse Adoptium\jdk-17.0.17.10-hotspot\bin\java.exe";
    static readonly Pack[] Packs = {
        new Pack { Key = "bettermc", Name = "Better MC", About = "Your own survival world. Starting takes a minute or two.",
            Folder = "survival-server", Mods = "Better MC", Port = 25592, Args = "@jvm_args.txt", World = "survival-2027" },
        new Pack { Key = "create", Name = "Create", About = "A creative world with Create, Chipped, Supplementaries and more. For trying things.",
            Folder = @"play-servers\create", Mods = "Create", Port = 25593, Args = "@user_jvm_args.txt -Dpomme.export.dir=none", World = "world" },
        new Pack { Key = "gregtech", Name = "GregTech", About = "A creative world with GregTech Modern. For trying things.",
            Folder = @"play-servers\gregtech", Mods = "GregTech", Port = 25594, Args = "@user_jvm_args.txt -Dpomme.export.dir=none", World = "world" },
    };

    readonly List<RadioButton> choices = new List<RadioButton>();
    readonly Label about = new Label(), status = new Label();
    readonly Button play, op, stop;
    readonly HashSet<string> players = new HashSet<string>();
    Process server; Pack running; bool ready, closing; string trouble = "";

    Pack Chosen { get { return Packs[Math.Max(0, choices.FindIndex(c => c.Checked))]; } }

    Launcher(string start) {
        Text = "Quince Launcher"; ClientSize = new Size(430, 400); StartPosition = FormStartPosition.CenterScreen;
        FormBorderStyle = FormBorderStyle.FixedSingle; MaximizeBox = false;
        BackColor = Color.FromArgb(32, 34, 40); ForeColor = Color.White; Font = new Font("Segoe UI", 10f);
        try { Icon = Icon.ExtractAssociatedIcon(Path.Combine(Here, @"Quince\Quince.exe")); } catch (Exception) { }
        Controls.Add(new Label { Text = "What do you want to play?", Font = new Font("Segoe UI", 14f, FontStyle.Bold), Location = new Point(20, 16), AutoSize = true });
        for (int i = 0; i < Packs.Length; i++) {
            var choice = new RadioButton { Text = Packs[i].Name, Location = new Point(28 + i * 130, 58), AutoSize = true, Checked = i == 0, Font = new Font("Segoe UI", 11f) };
            choice.CheckedChanged += delegate { Refresh_(); };
            choices.Add(choice); Controls.Add(choice);
        }
        about.Location = new Point(28, 92); about.Size = new Size(380, 42); about.ForeColor = Color.Silver; Controls.Add(about);
        play = Make("Open Quince", 20, 142, 390, 52, delegate { Play(); });
        play.Font = new Font("Segoe UI", 14f, FontStyle.Bold); play.BackColor = Color.FromArgb(46, 140, 80);
        op = Make("Give me OP", 20, 204, 190, 38, delegate { GiveOp(); });
        stop = Make("Save and stop the world", 220, 204, 190, 38, delegate { StopServer(); });
        Make("Open Prism", 20, 252, 190, 38, delegate { Open(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), @"Programs\PrismLauncher\prismlauncher.exe")); });
        Make("My to-do list", 220, 252, 190, 38, delegate { Open(Todo); });
        status.Location = new Point(20, 304); status.Size = new Size(390, 82); Controls.Add(status);
        FormClosing += Closing_;
        Refresh_(); Say("Ready.");
        int auto = Array.FindIndex(Packs, p => p.Key == start);
        if (auto >= 0) { choices[auto].Checked = true; Shown += delegate { Play(); }; }
    }

    Button Make(string text, int x, int y, int w, int h, EventHandler click) {
        var b = new Button { Text = text, Location = new Point(x, y), Size = new Size(w, h), FlatStyle = FlatStyle.Flat, BackColor = Color.FromArgb(56, 60, 70) };
        b.FlatAppearance.BorderSize = 0; b.Click += click; Controls.Add(b); return b;
    }

    void Say(string text) { status.Text = text; }

    void Refresh_() {
        about.Text = Chosen.About;
        bool on = server != null;
        foreach (var c in choices) c.Enabled = !on;
        op.Enabled = on && ready; stop.Enabled = on;
        play.Enabled = !on || ready;
    }

    static bool Listens(int port) {
        return IPGlobalProperties.GetIPGlobalProperties().GetActiveTcpListeners().Any(e => e.Port == port);
    }

    static string Extra(string name, string usual) {
        string value = Environment.GetEnvironmentVariable(name);
        return string.IsNullOrEmpty(value) ? usual : value;
    }

    void Play() {
        Pack pack = running ?? Chosen;
        if (server != null || Listens(pack.Port)) { StartQuince(pack); return; }
        string folder = Path.Combine(Here, pack.Folder);
        string world = Extra("QUINCE_LAUNCHER_WORLD", pack.World);
        foreach (string needed in new[] { Java, folder, Path.Combine(Here, @"Quince\Quince.exe"), Path.Combine(Here, @"Quince\modpacks", pack.Mods) })
            if (!File.Exists(needed) && !Directory.Exists(needed)) { Say("Missing: " + needed); return; }
        string forges = Path.Combine(folder, @"libraries\net\minecraftforge\forge");
        string forge = Directory.Exists(forges) ? Directory.GetDirectories(forges).FirstOrDefault(d => File.Exists(Path.Combine(d, "win_args.txt"))) : null;
        if (forge == null) { Say("There is no Forge server in " + folder); return; }
        string start = " @libraries/net/minecraftforge/forge/" + Path.GetFileName(forge) + "/win_args.txt nogui";
        trouble = "";
        var info = new ProcessStartInfo(Java, pack.Args + start + " --world \"" + world + "\"") {
            WorkingDirectory = folder, UseShellExecute = false, CreateNoWindow = true,
            RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true };
        players.Clear(); ready = false; running = pack;
        var started = new Process { StartInfo = info, EnableRaisingEvents = true };
        started.OutputDataReceived += (s, e) => { if (e.Data != null) Later(() => Line(e.Data)); };
        started.ErrorDataReceived += (s, e) => { if (!string.IsNullOrWhiteSpace(e.Data)) Later(() => { if (trouble == "") trouble = e.Data; }); };
        started.Exited += delegate { Later(Stopped); };
        try { started.Start(); } catch (Exception error) { running = null; Say("The server did not start: " + error.Message); return; }
        server = started;
        server.BeginOutputReadLine(); server.BeginErrorReadLine();
        Refresh_(); Say("Starting the " + pack.Name + " world. Quince opens by itself when it is ready, in a minute or two.");
    }

    void Later(Action action) {
        try { if (IsHandleCreated) BeginInvoke(action); } catch (InvalidOperationException) { }
    }

    void Line(string line) {
        if (!ready && Regex.IsMatch(line, @"\]: Done \([0-9.,]+s\)!")) { ready = true; Refresh_(); if (!closing) StartQuince(running); return; }
        Match joined = Regex.Match(line, @"\]: (\w{1,16}) joined the game$"), left = Regex.Match(line, @"\]: (\w{1,16}) left the game$");
        if (joined.Success) { players.Add(joined.Groups[1].Value); Say(joined.Groups[1].Value + " is in the world. Have fun!"); }
        if (left.Success) { players.Remove(left.Groups[1].Value); Say(left.Groups[1].Value + " left. The world is still on: press \"Save and stop\" when you are done."); }
    }

    void Stopped() {
        bool was = ready; string folder = running == null ? "" : running.Folder;
        server = null; running = null; ready = false; players.Clear();
        if (closing) { Close(); return; }
        Refresh_();
        Say(was ? "The world is saved and off." : "The server stopped before it was ready. The reason is at the end of " + folder + @"\logs\latest.log. " + trouble);
    }

    void StartQuince(Pack pack) {
        string quince = Path.Combine(Here, @"Quince\Quince.exe");
        string args = "--mod-pack \"" + Path.Combine(Here, @"Quince\modpacks", pack.Mods) + "\" --quick-access-multiplayer 127.0.0.1:" + pack.Port + " --no-update " + Extra("QUINCE_LAUNCHER_ARGS", "");
        try {
            Process.Start(new ProcessStartInfo(quince, args) { WorkingDirectory = Path.GetDirectoryName(quince), UseShellExecute = false });
            Say("Opening Quince. The first time in a new world it restarts once by itself.");
        } catch (Exception error) { Say("Quince did not open: " + error.Message); }
    }

    void Send(string command) {
        try { server.StandardInput.WriteLine(command); server.StandardInput.Flush(); } catch (Exception error) { Say("The server did not listen: " + error.Message); }
    }

    void GiveOp() {
        if (server == null || players.Count == 0) { Say("Nobody is in the world yet. Join first, then press it again."); return; }
        foreach (string name in players) Send("op " + name);
        Say("OP given to " + string.Join(", ", players) + ".");
    }

    void StopServer() {
        if (server == null) return;
        stop.Enabled = op.Enabled = play.Enabled = false;
        Say("Saving the world. This can take half a minute."); Send("stop");
    }

    void Closing_(object sender, FormClosingEventArgs e) {
        if (server == null || server.HasExited) return;
        // The server would go on without anyone who could save and stop it.
        e.Cancel = true;
        if (closing) return;
        if (e.CloseReason == CloseReason.UserClosing &&
            MessageBox.Show(this, "The world is still on. Save it, stop it and close?", Text, MessageBoxButtons.OKCancel) != DialogResult.OK) return;
        closing = true; StopServer();
    }

    void Open(string what) {
        try { Process.Start(new ProcessStartInfo(what) { UseShellExecute = true }); } catch (Exception error) { Say("Could not open it: " + error.Message); }
    }

    [STAThread]
    static void Main(string[] args) {
        bool first;
        using (new System.Threading.Mutex(true, "QuinceLauncher", out first)) {
            if (!first) { MessageBox.Show("Quince Launcher is open already.", "Quince Launcher"); return; }
            Application.EnableVisualStyles();
            Application.Run(new Launcher(args.Length == 2 && args[0] == "/play" ? args[1] : ""));
        }
    }
}
