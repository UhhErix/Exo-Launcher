using System.Text.Json.Serialization;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

[JsonSourceGenerationOptions(
    WriteIndented = true,
    PropertyNamingPolicy = JsonKnownNamingPolicy.CamelCase)]
[JsonSerializable(typeof(AppSettings))]
[JsonSerializable(typeof(SteamAccountSettings))]
internal sealed partial class SettingsJsonContext : JsonSerializerContext
{
}
