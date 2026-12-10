#include "commandline.h"

#include <QDir>
#include <QJsonArray>
#include <QProcess>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QtTest>

using namespace flowcharts;

class CommandLineTest : public QObject {
    Q_OBJECT
private slots:
    void defaultWorkerAndMultipleInputs() {
        QCommandLineParser parser;
        configureCommandLine(parser);
        QVERIFY(parser.parse({"flowcharts-desktop", "one file.py", QString::fromUtf8("café.py")}));
        const auto options = launchOptions(parser, "/project root");
        // Resolved through PATH only, so a `uv` in the launch directory is never run.
        QCOMPARE(options.program, QStandardPaths::findExecutable("uv"));
        // -P keeps the launch directory out of the module search.
        QCOMPARE(options.arguments,
                 QStringList({"run", "--project", QDir::toNativeSeparators("/project root"),
                              "--no-sync", "python", "-P", "-u", "-m", "pyflowcharts.desktop"}));
        QCOMPARE(options.workingDirectory, QString("/project root"));
        QCOMPARE(options.paths, QStringList({"one file.py", QString::fromUtf8("café.py")}));
    }
    void missingUvIsNotLookedUpElsewhere() {
        // A bare "uv" would let Windows run a uv.exe from the launch directory.
        QTemporaryDir empty;
        QVERIFY(empty.isValid());
        const auto path = qgetenv("PATH");
        qputenv("PATH", QFile::encodeName(empty.path()));
        QCommandLineParser parser;
        configureCommandLine(parser);
        QVERIFY(parser.parse({"flowcharts-desktop"}));
        const auto options = launchOptions(parser, "/project");
        qputenv("PATH", path);
        QVERIFY(options.program.isEmpty());
    }
    void bundledEngineNextToTheExecutableIsPreferred() {
        QTemporaryDir app;
        QVERIFY(app.isValid());
        QVERIFY(QDir(app.path()).mkdir("engine"));
#ifdef Q_OS_WIN
        const auto engine = app.filePath("engine/flowcharts-engine.exe");
#else
        const auto engine = app.filePath("engine/flowcharts-engine");
#endif
        QCommandLineParser parser;
        configureCommandLine(parser);
        QVERIFY(parser.parse({"app", "--engine-argument=extra", "src"}));
        // Without the engine, the development launcher runs this checkout's worker.
        QCOMPARE(launchOptions(parser, "/project", app.path()).workingDirectory,
                 QString("/project"));
        QFile file(engine);
        QVERIFY(file.open(QIODevice::WriteOnly));
        file.close();
        QVERIFY(file.setPermissions(file.permissions() | QFileDevice::ExeOwner));
        const auto options = launchOptions(parser, "/project", app.path());
        QCOMPARE(QFileInfo(options.program), QFileInfo(engine));
        QCOMPARE(options.arguments, QStringList({"extra"}));
        QCOMPARE(QFileInfo(options.workingDirectory), QFileInfo(app.filePath("engine")));
        QCOMPARE(options.paths, QStringList({"src"}));
        // --engine still replaces it.
        QVERIFY(parser.parse({"app", "--engine", "custom engine"}));
        QCOMPARE(launchOptions(parser, "/project", app.path()).program, QString("custom engine"));
    }
    void replacementEngineAndRepeatedArguments() {
        QCommandLineParser parser;
        configureCommandLine(parser);
        QVERIFY(parser.parse({"app", "--engine", "custom engine", "--engine-argument=--mode",
                              "--engine-argument=one value", "source/"}));
        const auto options = launchOptions(parser, "/unused");
        QCOMPARE(options.program, QString("custom engine"));
        QCOMPARE(options.arguments, QStringList({"--mode", "one value"}));
        QVERIFY(options.workingDirectory.isEmpty()); // runs where the caller started it
        QCOMPARE(options.paths, QStringList({"source/"}));
    }
    void defaultWorkerCanReceiveExtraArguments() {
        QCommandLineParser parser;
        configureCommandLine(parser);
        QVERIFY(parser.parse({"app", "--engine-argument=extra"}));
        QCOMPARE(launchOptions(parser, "/project").arguments.last(), QString("extra"));
    }
    void chartSettingsDefaultToTheEngineDefaults() {
        QCommandLineParser parser;
        configureCommandLine(parser);
        QVERIFY(parser.parse({"app", "src"}));
        const auto options = launchOptions(parser, "/project");
        QVERIFY(options.error.isEmpty());
        QVERIFY(options.settings == ChartSettings{});
        QCOMPARE(ChartSettings{}.options(), QJsonObject({{"show_variables", false},
                                                         {"show_parameters", true},
                                                         {"show_returns", true},
                                                         {"show_module", true},
                                                         {"max_label_length", 60}}));
    }
    void chartSettingsComeFromTheCliFlags() {
        QCommandLineParser parser;
        configureCommandLine(parser);
        QVERIFY(
            parser.parse({"app", "--variables", "--no-parameters", "--no-returns", "--no-module",
                          "--max-label", "25", "--exclude", "tests/", "--exclude=*.pyi", "src"}));
        const auto options = launchOptions(parser, "/project");
        QVERIFY(options.error.isEmpty());
        ChartSettings expected;
        expected.variables = true;
        expected.parameters = false;
        expected.returns = false;
        expected.moduleChart = false;
        expected.maxLabel = 25;
        expected.exclude = {"tests/", "*.pyi"};
        QVERIFY(options.settings == expected);
        QCOMPARE(options.paths, QStringList({"src"}));
        QCOMPARE(expected.openParams({"/a.py"}),
                 QJsonObject({{"paths", QJsonArray{"/a.py"}},
                              {"options", QJsonObject{{"show_variables", true},
                                                      {"show_parameters", false},
                                                      {"show_returns", false},
                                                      {"show_module", false},
                                                      {"max_label_length", 25}}},
                              {"exclude", QJsonArray{"tests/", "*.pyi"}}}));
    }
    void invalidChartSettingsAreReported_data() {
        QTest::addColumn<QStringList>("arguments");
        QTest::addColumn<QString>("flag");
        QTest::newRow("zero") << QStringList{"--max-label", "0"} << "--max-label";
        QTest::newRow("negative") << QStringList{"--max-label=-3"} << "--max-label";
        QTest::newRow("text") << QStringList{"--max-label", "wide"} << "--max-label";
        QTest::newRow("empty") << QStringList{"--exclude", ""} << "--exclude";
        QTest::newRow("slash") << QStringList{"--exclude", "//"} << "--exclude";
    }
    void invalidChartSettingsAreReported() {
        QFETCH(QStringList, arguments);
        QFETCH(QString, flag);
        QCommandLineParser parser;
        configureCommandLine(parser);
        QVERIFY(parser.parse(QStringList{"app"} + arguments));
        const auto error = launchOptions(parser, "/project").error;
        QVERIFY2(error.contains(flag), qPrintable(error));
    }
    void invalidChartFlagsStopTheLaunch() {
        QProcess app;
        app.start(QCoreApplication::applicationDirPath() + "/flowcharts-desktop",
                  {"--max-label", "0", "src"});
        QVERIFY(app.waitForFinished(30000));
        QCOMPARE(app.exitStatus(), QProcess::NormalExit);
        QCOMPARE(app.exitCode(), 1);
        QVERIFY(app.readAllStandardError().contains(
            "error: --max-label: must be a positive integer, got '0'"));
    }
    void malformedFlagsAreRejected() {
        QCommandLineParser parser;
        configureCommandLine(parser);
        QVERIFY(!parser.parse({"app", "--unknown"}));
        QVERIFY(!parser.errorText().isEmpty());
        QVERIFY(!parser.parse({"app", "--engine"}));
    }
};
QTEST_GUILESS_MAIN(CommandLineTest)
#include "test_commandline.moc"
