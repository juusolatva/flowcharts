#pragma once

#include "chartsettings.h"

#include <QCommandLineParser>

namespace flowcharts {

struct LaunchOptions {
    QString program;
    QStringList arguments;
    QStringList paths;
    QString workingDirectory; // empty: the caller's directory
    ChartSettings settings;
    QString error; // Why the chart flags cannot be used; empty when they can.
};

void configureCommandLine(QCommandLineParser &parser);
// The engine is the one given with --engine, else the bundled engine/flowcharts-engine in
// applicationDirectory (a release package), else this checkout's worker run through uv.
LaunchOptions launchOptions(const QCommandLineParser &parser, const QString &projectDirectory,
                            const QString &applicationDirectory = {});

} // namespace flowcharts
