using System;

internal static class StandaloneSetupTests
{
    private static int Main()
    {
        string[][] cases = {
            new[] { "", "\"\"" },
            new[] { "plain", "\"plain\"" },
            new[] { "path with spaces", "\"path with spaces\"" },
            new[] { "E:\\folder\\", "\"E:\\folder\\\\\"" },
            new[] { "a\"b", "\"a\\\"b\"" },
            new[] { "a\\\"b", "\"a\\\\\\\"b\"" }
        };
        foreach (string[] item in cases)
            if (StandaloneSetup.QuoteArgument(item[0]) != item[1])
                throw new Exception("Argument quoting failed for " + item[0]);
        if (!StandaloneSetup.IsGuiRequest(new string[0]) ||
            !StandaloneSetup.IsGuiRequest(new[] { "--gui", "--sandbox", "test" }) ||
            StandaloneSetup.IsGuiRequest(new[] { "install", "--sandbox", "test" }) ||
            StandaloneSetup.IsGuiRequest(new[] { "--gui", "--cli" }))
            throw new Exception("GUI/CLI mode selection failed");
        Console.WriteLine("10 bootstrap quoting and mode checks passed.");
        return 0;
    }
}
