#include "commandline.h"

#include <QDir>
#include <QFileInfo>
#include <QStandardPaths>

namespace flowcharts {

void configureCommandLine(QCommandLineParser &parser) {
    parser.setApplicationDescription("Native flowchart explorer (Qt Widgets)");
    parser.addHelpOption();
    parser.addVersionOption();
    parser.addPositionalArgument("paths", "Source files or directories to open", "[paths…]");
    parser.addOption({"engine", "Engine executable speaking desktop protocol v2", "program"});
    parser.addOption({"engine-argument", "Engine argument (repeatable)", "argument"});
    // The chart options of the `pyflowcharts` CLI; the View menu changes them later.
    parser.addOption({"variables", "Show plain variable assignments"});
    parser.addOption({"no-parameters", "Hide parameters in the start node"});
    parser.addOption({"no-returns", "Hide returned values in return nodes"});
    parser.addOption({"no-module", "Never chart module-level code"});
    parser.addOption({"max-label", "Truncate node labels to N characters (default: 60)", "N"});
    parser.addOption({"exclude",
                      "Skip matching files and directories when walking a directory; a pattern "
                      "without '/' matches names, one with '/' the relative path, and a trailing "
                      "'/' matches directories only (repeatable)",
                      "GLOB"});
}

namespace {

// The chart settings the flags ask for; error says why they cannot be used.
ChartSettings chartSettings(const QCommandLineParser &parser, QString &error) {
    ChartSettings settings;
    settings.variables = parser.isSet("variables");
    settings.parameters = !parser.isSet("no-parameters");
    settings.returns = !parser.isSet("no-returns");
    settings.moduleChart = !parser.isSet("no-module");
    if (parser.isSet("max-label")) {
        bool ok = false;
        settings.maxLabel = parser.value("max-label").toInt(&ok);
        if (!ok || settings.maxLabel < 1)
            error = QString("--max-label: must be a positive integer, got '%1'")
                        .arg(parser.value("max-label"));
    }
    for (const auto &pattern : parser.values("exclude")) {
        if (const auto problem = excludeProblem(pattern); !problem.isEmpty() && error.isEmpty())
            error = "--exclude: " + problem;
    }
    settings.exclude = parser.values("exclude");
    return settings;
}

// A release package's frozen engine: engine/flowcharts-engine(.exe) beside the executable.
QString bundledEngine(const QString &applicationDirectory) {
    if (applicationDirectory.isEmpty())
        return {};
    return QStandardPaths::findExecutable("flowcharts-engine",
                                          {QDir(applicationDirectory).filePath("engine")});
}

// Development builds use this checkout. Nothing in the launch directory may take part: `uv` is
// looked up on PATH only and left empty when missing (on Windows, a bare program name can also
// be found in the current directory), the worker runs in the checkout, and -P keeps the current
// directory out of Python's module search. Source paths are made absolute by the GUI.
void developmentEngine(const QString &projectDirectory, LaunchOptions &options) {
    options.program = QStandardPaths::findExecutable("uv");
    options.arguments = {"run", "--project", QDir::toNativeSeparators(projectDirectory),
                         "--no-sync"};
    options.arguments << "python" << "-P" << "-u" << "-m" << "pyflowcharts.desktop";
    options.workingDirectory = projectDirectory;
}

} // namespace

LaunchOptions launchOptions(const QCommandLineParser &parser, const QString &projectDirectory,
                            const QString &applicationDirectory) {
    LaunchOptions options;
    options.paths = parser.positionalArguments();
    options.settings = chartSettings(parser, options.error);
    if (parser.isSet("engine")) {
        options.program = parser.value("engine");
    } else if (const auto bundled = bundledEngine(applicationDirectory); !bundled.isEmpty()) {
        options.program = bundled;
        options.workingDirectory = QFileInfo(bundled).absolutePath();
    } else {
        developmentEngine(projectDirectory, options);
    }
    options.arguments.append(parser.values("engine-argument"));
    return options;
}

} // namespace flowcharts
