#include "commandline.h"
#include "mainwindow.h"

#include <QApplication>
#include <QMessageBox>

#include <cstdio>

#ifdef Q_OS_WIN
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#endif

namespace {

// A Windows GUI program started from Explorer or a shortcut has no standard error to write to.
bool hasStandardError() {
#ifdef Q_OS_WIN
    const HANDLE handle = GetStdHandle(STD_ERROR_HANDLE);
    return handle != nullptr && handle != INVALID_HANDLE_VALUE;
#else
    return true;
#endif
}

// Like QCommandLineParser's own errors: on standard error, else in a message box.
void reportLaunchError(const QString &message) {
    const auto text = QString("%1: error: %2").arg(QCoreApplication::applicationName(), message);
    if (hasStandardError()) {
        std::fprintf(stderr, "%s\n", qPrintable(text));
        return;
    }
    QMessageBox box(QMessageBox::Critical, QCoreApplication::applicationName(), text);
    box.setTextFormat(Qt::PlainText); // the message quotes what was typed
    box.exec();
}

} // namespace

int main(int argc, char **argv) {
    QApplication app(argc, argv);
    QCoreApplication::setApplicationName("flowcharts-desktop");
    QCoreApplication::setApplicationVersion(FLOWCHARTS_VERSION);
    QCoreApplication::setOrganizationName("Flowcharts");
    QCommandLineParser parser;
    flowcharts::configureCommandLine(parser);
    parser.process(app);
    const auto options = flowcharts::launchOptions(parser, FLOWCHARTS_PROJECT_DIR,
                                                   QCoreApplication::applicationDirPath());
    if (!options.error.isEmpty()) {
        reportLaunchError(options.error);
        return 1;
    }
    flowcharts::MainWindow window(options.program, options.arguments, options.workingDirectory);
    window.setChartSettings(options.settings);
    window.show();
    if (!options.paths.isEmpty())
        window.openPaths(options.paths);
    return app.exec();
}
