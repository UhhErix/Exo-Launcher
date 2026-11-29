using System.Runtime.CompilerServices;
using ExoLauncher.Helpers;
using ExoLauncher.Shell.Scene;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Markup;
using Microsoft.UI.Xaml.Media;
using Windows.UI;

namespace ExoLauncher;

public static partial class MainWindow
{
    private const double SheetRadius = 24;
    private sealed record PageCard(Grid Layer, Action Dismiss);
    private static readonly ConditionalWeakTable<WebView2, PageCard> PageCards = new();
    private static ControlTemplate? _capsuleTemplate;

    internal static void ShowPageError(WebView2 view, string cause, Action retry)
    {
        var look = ConfirmLook.Void;
        var again = Capsule("Try again", look, look.Primary, look.PrimaryInk, look.PrimaryHover, Microsoft.UI.Colors.Transparent);
        var tried = false;
        again.Click += (_, _) =>
        {
            if (tried) return;
            tried = true;
            retry();
        };
        OpenPageCard(view, ExoConnectedTheme.PageColor(), look, cause, static () => { }, again);
    }

    internal static Task<bool> AskOverPage(WebView2 view, string question, string action)
    {
        if (PageCards.TryGetValue(view, out _)) return Task.FromResult(false);
        var answer = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        var look = ConfirmLook.Void;
        var cancel = Capsule("Cancel", look, look.Fill, look.Ink, look.Hover, look.Rim);
        var go = Capsule(action, look, look.Primary, look.PrimaryInk, look.PrimaryHover, Microsoft.UI.Colors.Transparent);
        void Gone(object sender, RoutedEventArgs e) => ClearPageCard(view);
        void Answer(bool yes)
        {
            answer.TrySetResult(yes);
            ClearPageCard(view);
        }
        cancel.Click += (_, _) => Answer(false);
        go.Click += (_, _) => Answer(true);
        var layer = OpenPageCard(view, look.Scrim, look, question, () =>
        {
            view.Unloaded -= Gone;
            answer.TrySetResult(false);
        }, cancel, go);
        if (layer is null) return Task.FromResult(false);
        layer.KeyDown += (_, e) =>
        {
            if (e.Key != Windows.System.VirtualKey.Escape) return;
            e.Handled = true;
            Answer(false);
        };
        view.Unloaded += Gone;
        return answer.Task;
    }

    internal static void ClearPageCard(WebView2 view)
    {
        if (!PageCards.TryGetValue(view, out var card)) return;
        PageCards.Remove(view);
        (card.Layer.Parent as Panel)?.Children.Remove(card.Layer);
        card.Dismiss();
    }

    private static Grid? OpenPageCard(WebView2 view, Color background, ConfirmLook look, string title, Action dismiss,
        params Button[] buttons)
    {
        ClearPageCard(view);
        if (view.Parent is not Panel parent) return null;
        var layer = new Grid
        {
            Background = new SolidColorBrush(background), Margin = view.Margin, Width = view.Width, Height = view.Height,
            HorizontalAlignment = view.HorizontalAlignment, VerticalAlignment = view.VerticalAlignment,
            RequestedTheme = ElementTheme.Dark,
        };
        Grid.SetRow(layer, Grid.GetRow(view));
        Grid.SetRowSpan(layer, Grid.GetRowSpan(view));
        Grid.SetColumn(layer, Grid.GetColumn(view));
        Grid.SetColumnSpan(layer, Grid.GetColumnSpan(view));
        var content = new StackPanel();
        content.Children.Add(new TextBlock
        {
            Text = title, FontFamily = new FontFamily(Tokens.Font), FontSize = 20, FontWeight = FontWeights.SemiBold,
            Foreground = new SolidColorBrush(look.Ink), TextAlignment = TextAlignment.Center, TextWrapping = TextWrapping.Wrap,
        });
        var row = new Grid { ColumnSpacing = 8, Margin = new Thickness(0, 24, 0, 0) };
        foreach (var button in buttons)
        {
            Grid.SetColumn(button, row.ColumnDefinitions.Count);
            row.ColumnDefinitions.Add(new ColumnDefinition());
            row.Children.Add(button);
        }
        content.Children.Add(row);
        layer.Children.Add(new Border
        {
            Background = new SolidColorBrush(look.Glass), BorderBrush = new SolidColorBrush(look.Rim), BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(SheetRadius), Padding = new Thickness(28, 28, 28, 24), MaxWidth = 420,
            Margin = new Thickness(16), HorizontalAlignment = HorizontalAlignment.Stretch, VerticalAlignment = VerticalAlignment.Center,
            Child = content,
        });
        parent.Children.Insert(parent.Children.IndexOf(view) + 1, layer);
        PageCards.AddOrUpdate(view, new PageCard(layer, dismiss));
        buttons[0].Loaded += (_, _) => buttons[0].Focus(FocusState.Programmatic);
        return layer;
    }

    private static Button Capsule(string label, ConfirmLook look, Color fill, Color ink, Color hover, Color edge)
    {
        var button = new Button
        {
            Content = label, FontFamily = new FontFamily(Tokens.Font), FontSize = 13, FontWeight = FontWeights.Medium,
            Height = 32, CornerRadius = new CornerRadius(16), Padding = new Thickness(14, 0, 14, 0), HorizontalAlignment = HorizontalAlignment.Stretch,
            Background = new SolidColorBrush(fill), Foreground = new SolidColorBrush(ink),
            BorderBrush = new SolidColorBrush(edge), BorderThickness = new Thickness(1), UseSystemFocusVisuals = true,
            FocusVisualPrimaryBrush = new SolidColorBrush(look.Ink), FocusVisualSecondaryBrush = new SolidColorBrush(look.Glass),
            FocusVisualPrimaryThickness = new Thickness(2), FocusVisualSecondaryThickness = new Thickness(0),
            Template = _capsuleTemplate ??= (ControlTemplate)XamlReader.Load("""
                <ControlTemplate xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" TargetType="Button">
                  <Border Background="{TemplateBinding Background}" BorderBrush="{TemplateBinding BorderBrush}" BorderThickness="{TemplateBinding BorderThickness}" BackgroundSizing="InnerBorderEdge" CornerRadius="{TemplateBinding CornerRadius}" Padding="{TemplateBinding Padding}">
                    <ContentPresenter Content="{TemplateBinding Content}" FontFamily="{TemplateBinding FontFamily}" FontSize="{TemplateBinding FontSize}" FontWeight="{TemplateBinding FontWeight}" Foreground="{TemplateBinding Foreground}" HorizontalAlignment="Center" VerticalAlignment="Center"/>
                  </Border>
                </ControlTemplate>
                """),
        };
        var rest = button.Background;
        var lifted = new SolidColorBrush(hover.A == 255 ? hover : Blend(fill, hover));
        button.PointerEntered += (_, _) => button.Background = lifted;
        button.PointerExited += (_, _) => button.Background = rest;
        return button;
    }

    private static Color Blend(Color under, Color over)
    {
        var a = over.A / 255.0;
        byte Mix(byte u, byte o) => (byte)Math.Round(under.A == 0 ? o : u * (1 - a) + o * a);
        return Color.FromArgb(Math.Max(under.A, over.A), Mix(under.R, over.R), Mix(under.G, over.G), Mix(under.B, over.B));
    }

    private sealed record ConfirmLook(Color Glass, Color Rim, Color Ink, Color Secondary, Color Fill, Color Hover, Color Bad,
        Color Primary, Color PrimaryInk, Color PrimaryHover, Color Scrim, Color Selection)
    {
        internal static readonly ConfirmLook Void = new(Rgb(0, 0, 0), Argb(36, 255, 255, 255), Rgb(0xff, 0xff, 0xff), Rgb(0xdc, 0xdc, 0xdc),
            Argb(0, 0, 0, 0), Argb(26, 255, 255, 255), Rgb(0xff, 0x79, 0x79),
            Rgb(0xff, 0xff, 0xff), Rgb(0, 0, 0), Rgb(0xe8, 0xe8, 0xe8), Argb(153, 0, 0, 0), Argb(77, 255, 255, 255));

        private static Color Rgb(byte r, byte g, byte b) => Color.FromArgb(255, r, g, b);
        private static Color Argb(byte a, byte r, byte g, byte b) => Color.FromArgb(a, r, g, b);
    }
}
