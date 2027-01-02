using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

internal static class BootstrapChild
{
    [DllImport("kernel32.dll")]
    private static extern IntPtr GetConsoleWindow();

    private static int Main(string[] args)
    {
        string record = Environment.GetEnvironmentVariable("CELESTIA_BOOTSTRAP_TEST_RECORD");
        if (String.IsNullOrEmpty(record)) return 90;
        var lines = new List<string> { GetConsoleWindow() == IntPtr.Zero ? "no-console-window" : "console-window",
            Directory.GetCurrentDirectory() };
        foreach (string argument in args) lines.Add(Convert.ToBase64String(Encoding.UTF8.GetBytes(argument)));
        File.WriteAllLines(record, lines);
        if (Array.IndexOf(args, "--gui") >= 0) return 0;
        Console.OutputEncoding = new UTF8Encoding(false);
        Console.WriteLine("Fixture UTF8 \u2665");
        Console.Error.WriteLine("Fixture UTF8 error \u2665");
        for (int index = 0; index < 500; ++index)
        {
            Console.WriteLine("Fixture stdout " + index + new string('x', 64));
            Console.Error.WriteLine("Fixture stderr " + index + new string('y', 64));
        }
        return 23;
    }
}
