using System;
using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Reflection;

[assembly: AssemblyTitle("Celestia-X1 Setup")]
[assembly: AssemblyProduct("Celestia-X1 Desktop Shell")]
[assembly: AssemblyVersion("0.5.0.0")]

internal static class StandaloneSetup
{
    private static int Main(string[] args)
    {
        string options = "";
        if (args.Length == 3 && args[0] == "install" && args[1] == "--sandbox" &&
            !string.IsNullOrWhiteSpace(args[2]) && !args[2].Contains("\""))
        {
            string sandbox = Path.GetFullPath(args[2]);
            if (Directory.Exists(sandbox) || File.Exists(sandbox))
            {
                Console.Error.WriteLine("Choose a new directory for the sandbox.");
                return 2;
            }
            options = "install --sandbox \"" + sandbox.TrimEnd('\\') + "\"";
        }
        else if (args.Length != 0)
        {
            Console.Error.WriteLine("Usage: Celestia-X1-Setup.exe [install --sandbox <folder>]");
            return 2;
        }

        string temp = Path.Combine(Path.GetTempPath(), "cx1-" + Guid.NewGuid().ToString("N"));
        try
        {
            Console.WriteLine("Preparing Celestia-X1 Setup...");
            using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("bundle.zip"))
            using (var zip = new ZipArchive(stream, ZipArchiveMode.Read))
                zip.ExtractToDirectory(temp);

            string[] roots = Directory.GetDirectories(temp, "Celestia-X1-v*-Windows-x64");
            if (roots.Length != 1) throw new InvalidDataException("Invalid release layout");
            var start = new ProcessStartInfo(Path.Combine(roots[0], "celestia-setup.exe"), options) {
                UseShellExecute = false, WorkingDirectory = roots[0]
            };
            using (var setup = Process.Start(start))
            {
                setup.WaitForExit();
                return setup.ExitCode;
            }
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(error.Message);
            return 1;
        }
        finally
        {
            try { if (Directory.Exists(temp)) Directory.Delete(temp, true); }
            catch (IOException error) { Console.Error.WriteLine(error.Message); }
            catch (UnauthorizedAccessException error) { Console.Error.WriteLine(error.Message); }
        }
    }
}
