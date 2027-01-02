using System;
using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;

[assembly: AssemblyTitle("Celestia-X1 Setup")]
[assembly: AssemblyProduct("Celestia-X1 Desktop Shell")]
[assembly: AssemblyVersion("0.5.0.0")]

internal static class StandaloneSetup
{
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool AttachConsole(uint processId);
    [DllImport("kernel32.dll")]
    private static extern IntPtr GetStdHandle(int kind);
    [DllImport("kernel32.dll")]
    private static extern bool SetStdHandle(int kind, IntPtr handle);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int MessageBox(IntPtr owner, string text, string title, uint type);

    internal static bool IsGuiRequest(string[] args)
    {
        return args.Length == 0 || (Array.IndexOf(args, "--gui") >= 0 &&
            Array.IndexOf(args, "--cli") < 0);
    }

    internal static string QuoteArgument(string value)
    {
        var quoted = new StringBuilder("\"");
        int slashes = 0;
        foreach (char character in value)
        {
            if (character == '\\') { ++slashes; continue; }
            quoted.Append('\\', character == '"' ? slashes * 2 + 1 : slashes);
            quoted.Append(character);
            slashes = 0;
        }
        return quoted.Append('\\', slashes * 2).Append('"').ToString();
    }

    private static void PrepareCliConsole()
    {
        // Attaching preserves the caller's console. Redirected pipe handles must survive attachment.
        int[] kinds = { -10, -11, -12 };
        IntPtr[] handles = Array.ConvertAll(kinds, GetStdHandle);
        AttachConsole(uint.MaxValue);
        for (int index = 0; index < kinds.Length; ++index)
            if (handles[index] != IntPtr.Zero && handles[index] != new IntPtr(-1))
                SetStdHandle(kinds[index], handles[index]);
        Console.SetOut(new StreamWriter(Console.OpenStandardOutput(),
            Console.IsOutputRedirected ? new UTF8Encoding(false) : Console.OutputEncoding) { AutoFlush = true });
        Console.SetError(new StreamWriter(Console.OpenStandardError(),
            Console.IsErrorRedirected ? new UTF8Encoding(false) : Console.OutputEncoding) { AutoFlush = true });
    }

    private static int Main(string[] args)
    {
        bool gui = IsGuiRequest(args);
        if (!gui) PrepareCliConsole();
        string options = args.Length == 0 ? "--gui" :
            string.Join(" ", Array.ConvertAll(args, QuoteArgument));
        string temp = Path.Combine(Path.GetTempPath(), "cx1-" + Guid.NewGuid().ToString("N"));
        try
        {
            if (args.Length == 3 && args[0] == "install" && args[1] == "--sandbox")
            {
                string sandbox = Path.GetFullPath(args[2]);
                if (Directory.Exists(sandbox) || File.Exists(sandbox))
                {
                    Console.Error.WriteLine("Choose a new directory for the sandbox.");
                    return 2;
                }
                options = "install --sandbox " + QuoteArgument(sandbox);
            }
            if (!gui) Console.WriteLine("Preparing Celestia-X1 Setup...");
            using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("bundle.zip"))
            {
                if (stream == null) throw new InvalidDataException("Installer payload is missing. Download the installer again.");
                using (var zip = new ZipArchive(stream, ZipArchiveMode.Read))
                    zip.ExtractToDirectory(temp);
            }

            string[] roots = Directory.GetDirectories(temp, "Celestia-X1-v*-Windows-x64");
            if (roots.Length != 1) throw new InvalidDataException("Invalid release layout");
            var start = new ProcessStartInfo(Path.Combine(roots[0], "celestia-setup.exe"), options) {
                UseShellExecute = false, WorkingDirectory = roots[0], CreateNoWindow = true,
                RedirectStandardOutput = !gui, RedirectStandardError = !gui
            };
            if (!gui) { start.StandardOutputEncoding = Encoding.UTF8; start.StandardErrorEncoding = Encoding.UTF8; }
            using (var setup = Process.Start(start))
            {
                if (!gui)
                {
                    setup.OutputDataReceived += (sender, item) => { if (item.Data != null) Console.WriteLine(item.Data); };
                    setup.ErrorDataReceived += (sender, item) => { if (item.Data != null) Console.Error.WriteLine(item.Data); };
                    setup.BeginOutputReadLine();
                    setup.BeginErrorReadLine();
                }
                setup.WaitForExit();
                return setup.ExitCode;
            }
        }
        catch (Exception error)
        {
            if (gui) MessageBox(IntPtr.Zero, error.Message + "\n\nSetup could not be prepared or run. If installation started, review its Installation Log before retrying.",
                "Celestia-X1 Setup", 0x10);
            else Console.Error.WriteLine(error.Message);
            return 1;
        }
        finally
        {
            try { if (Directory.Exists(temp)) Directory.Delete(temp, true); }
            catch (IOException error) { ReportCleanupError(gui, temp, error); }
            catch (UnauthorizedAccessException error) { ReportCleanupError(gui, temp, error); }
        }
    }

    private static void ReportCleanupError(bool gui, string temp, Exception error)
    {
        string message = "Temporary setup files could not be removed from " + temp + ".\n" + error.Message;
        if (gui) MessageBox(IntPtr.Zero, message, "Celestia-X1 Setup cleanup", 0x30);
        else Console.Error.WriteLine(message);
    }
}
