using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Text;

[assembly: AssemblyTitle("TraceWave Studio Native Setup")]
[assembly: AssemblyProduct("TraceWave Studio")]

internal static class TraceWaveNativeSetup
{
    private const string Installer = "install-windows.ps1";
    private const string Package = "studio.zip";
    private const string Identity = "studio-sha256.txt";

    /// @brief 새 설치, 묶음 확인 또는 설치 파일 제거를 요청한 매개변수로 실행한다.
    private static int Main(string[] arguments)
    {
        Console.OutputEncoding = Encoding.UTF8;
        if (Array.Exists(arguments, value => Is(value, "-Help") || value == "/?"))
        {
            Console.WriteLine("TraceWave Studio Setup [-InstallPath 경로] [-Remove | -VerifyPackage] [-NoPause]");
            return 0;
        }
        bool quiet = Array.Exists(arguments, value => Is(value, "-NoPause"));
        int result;
        try
        {
            result = Run(arguments);
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(error.Message);
            result = 1;
        }
        if (!quiet && !Console.IsInputRedirected)
        {
            Console.WriteLine("Enter 키를 눌러 닫습니다.");
            Console.ReadLine();
        }
        return result;
    }

    /// @brief 생성한 실행 전용 폴더의 설치 스크립트와 내장 묶음을 실행한다.
    private static int Run(string[] arguments)
    {
        string path = null;
        bool verify = false;
        bool remove = false;
        for (int index = 0; index < arguments.Length; ++index)
        {
            string argument = arguments[index];
            if (Is(argument, "-InstallPath") && path == null && index + 1 < arguments.Length)
            {
                path = arguments[++index];
            }
            else if (Is(argument, "-VerifyPackage") && !verify)
            {
                verify = true;
            }
            else if (Is(argument, "-Remove") && !remove)
            {
                remove = true;
            }
            else if (!Is(argument, "-NoPause"))
            {
                throw new ArgumentException("알 수 없거나 중복된 설치 옵션입니다. " + argument);
            }
        }
        if (verify && (remove || path != null))
        {
            throw new ArgumentException("묶음 확인에는 설치 경로와 제거 옵션을 사용할 수 없습니다.");
        }
        if (!verify)
        {
            path = Path.GetFullPath(path ?? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "TraceWave Studio Native"));
        }
        string stage = Path.Combine(Path.GetTempPath(), "TraceWaveNativeSetup-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(stage);
        try
        {
            string script = SaveResource(stage, Installer);
            var options = new List<string> { "-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "RemoteSigned", "-File", script };
            if (!verify)
            {
                options.AddRange(new[] { "-InstallPath", path });
            }
            if (remove)
            {
                options.Add("-Remove");
            }
            else
            {
                string bundle = SaveResource(stage, Package);
                string identity = SaveResource(stage, Identity);
                options.AddRange(new[] { "-Package", bundle, "-ExpectedSha256", File.ReadAllText(identity).Trim() });
                if (verify)
                {
                    options.Add("-VerifyPackage");
                }
            }
            string powershell = Path.Combine(Environment.SystemDirectory, @"WindowsPowerShell\v1.0\powershell.exe");
            var start = new ProcessStartInfo(powershell, String.Join(" ", options.ConvertAll(Quote)));
            start.UseShellExecute = false;
            start.EnvironmentVariables.Remove("PSModulePath");
            using (Process process = Process.Start(start))
            {
                process.WaitForExit();
                return process.ExitCode;
            }
        }
        finally
        {
            foreach (string name in new[] { Installer, Package, Identity })
            {
                File.Delete(Path.Combine(stage, name));
            }
            Directory.Delete(stage);
        }
    }

    /// @brief 지정 자원만 임시 디렉터리에 새 파일로 기록한다.
    private static string SaveResource(string directory, string name)
    {
        string path = Path.Combine(directory, name);
        using (Stream source = Assembly.GetExecutingAssembly().GetManifestResourceStream(name))
        {
            if (source == null)
            {
                throw new InvalidDataException("필수 설치 자원이 없습니다. " + name);
            }
            using (var output = new FileStream(path, FileMode.CreateNew, FileAccess.Write, FileShare.None))
            {
                source.CopyTo(output);
            }
        }
        return path;
    }

    private static bool Is(string value, string option)
    {
        return String.Equals(value, option, StringComparison.OrdinalIgnoreCase);
    }

    /// @brief Windows 명령행에서 공백과 따옴표, 끝 역슬래시가 포함된 인수를 유지한다.
    private static string Quote(string value)
    {
        var result = new StringBuilder("\"");
        int slashes = 0;
        foreach (char character in value)
        {
            if (character == '\\')
            {
                ++slashes;
                continue;
            }
            result.Append('\\', character == '"' ? 2 * slashes + 1 : slashes);
            result.Append(character);
            slashes = 0;
        }
        result.Append('\\', 2 * slashes);
        return result.Append('"').ToString();
    }
}
