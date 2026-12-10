// A protocol peer used only by QProcess integration tests.
//   --diagnostics-once   the first "open" snapshot carries one diagnostic message
//   --refresh-delay=MS   wait before answering "refresh"
//   --refresh-fails      answer "refresh" with an error
//   --refresh-script=A,B answer the Nth "refresh" by the Nth item: "ok", or an error
//                        "refresh failed: <item>"; refreshes past the end succeed
//   --open-fails         answer "open" with an error
//   --open-fails-at=N    answer the Nth "open" request with an error (repeatable)
//   --graph-delay=MS     wait before answering "graph"
//   --graph-fails        answer "graph" with the error "layout failed"
//   --graph-layout       answer "graph" with a layout of one node, named after the requested
//                        qualname or "callgraph"
//   --graph-generation=N answer "graph" for generation N (with --graph-layout)
//   --graph-bad-layout   answer "graph" with a layout the GUI rejects
//   --with-chart         each "open" snapshot holds a.py with the function f
//   --report-cwd         each "open" snapshot carries "<working directory>\n<process id>"
//   --report-open        each "open" snapshot carries "generation N: <params as JSON>"
#include <QCoreApplication>
#include <QDir>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QStringList>
#include <QThread>

#include <iostream>
#include <string>

namespace {

struct Options {
    bool diagnosticsOnce = false;
    bool refreshFails = false;
    bool openFails = false;
    QList<int> openFailsAt;
    bool reportCwd = false;
    bool reportOpen = false;
    bool graphFails = false;
    bool graphLayout = false;
    bool graphBadLayout = false;
    bool withChart = false;
    int refreshDelay = 0;
    int graphDelay = 0;
    int graphGeneration = -1; // -1: the current generation
    QStringList refreshScript;
};

// The options that take a value: --name=value.
void parseValues(const QStringList &arguments, Options &options) {
    for (const auto &argument : arguments) {
        const auto value = argument.section('=', 1);
        if (argument.startsWith("--refresh-delay="))
            options.refreshDelay = value.toInt();
        if (argument.startsWith("--graph-delay="))
            options.graphDelay = value.toInt();
        if (argument.startsWith("--open-fails-at="))
            options.openFailsAt.append(value.toInt());
        if (argument.startsWith("--graph-generation="))
            options.graphGeneration = value.toInt();
        if (argument.startsWith("--refresh-script="))
            options.refreshScript = value.split(',');
    }
}

Options parseOptions(const QStringList &arguments) {
    Options options;
    options.diagnosticsOnce = arguments.contains("--diagnostics-once");
    options.refreshFails = arguments.contains("--refresh-fails");
    options.openFails = arguments.contains("--open-fails");
    options.reportCwd = arguments.contains("--report-cwd");
    options.reportOpen = arguments.contains("--report-open");
    options.graphFails = arguments.contains("--graph-fails");
    options.graphLayout = arguments.contains("--graph-layout");
    options.graphBadLayout = arguments.contains("--graph-bad-layout");
    options.withChart = arguments.contains("--with-chart");
    parseValues(arguments, options);
    return options;
}

struct State {
    int generation = 0; // successful opens
    int opens = 0;      // all opens
    int refreshes = 0;  // all refreshes
};

// The --refresh-script item of the current refresh, "ok" past the end.
QString refreshStep(const Options &options, const State &state) {
    return state.refreshes <= options.refreshScript.size()
               ? options.refreshScript[state.refreshes - 1]
               : QString("ok");
}

QString errorMessage(const QString &method, const Options &options, const State &state) {
    if (method == "refresh")
        return options.refreshScript.isEmpty() ? "refresh failed"
                                               : "refresh failed: " + refreshStep(options, state);
    if (method == "open")
        return "open failed";
    if (method == "graph")
        return "layout failed";
    return "recoverable";
}

QJsonArray entries(const Options &options) {
    if (!options.withChart)
        return {};
    const QJsonArray functions{QJsonObject{{"qualname", "f"}, {"line", 1}, {"end_line", 2}}};
    return {QJsonObject{{"key", "a"}, {"source", "/a.py"}, {"doc", 0}, {"functions", functions}}};
}

QJsonArray documents(const Options &options) {
    if (!options.withChart)
        return {};
    const QJsonObject document{{"schema_version", 3},
                               {"source", "/a.py"},
                               {"module_name", "a"},
                               {"functions", QJsonArray{QJsonObject{{"qualname", "f"}}}}};
    return {QJsonObject{{"source_text", "def f():\n    pass\n"}, {"document", document}}};
}

QJsonObject snapshot(int generation, const Options &options, const QJsonObject &params) {
    QJsonArray messages;
    if (options.diagnosticsOnce && generation == 1)
        messages.append("problem");
    if (options.reportCwd)
        messages.append(QDir::currentPath() + '\n' +
                        QString::number(QCoreApplication::applicationPid()));
    if (options.reportOpen)
        messages.append(
            QString("generation %1: %2")
                .arg(generation)
                .arg(QString::fromUtf8(QJsonDocument(params).toJson(QJsonDocument::Compact))));
    return QJsonObject{{"generation", generation},
                       {"entries", entries(options)},
                       {"messages", messages},
                       {"documents", documents(options)}};
}

QJsonObject graph(const QJsonObject &params, const Options &options, const State &state) {
    if (!options.graphLayout && !options.graphBadLayout)
        return {};
    const auto qualname = params["qualname"].toString();
    const QJsonObject node{{"name", qualname.isEmpty() ? QString("callgraph") : qualname}};
    const auto layout = options.graphBadLayout
                            ? QJsonObject{}
                            : QJsonObject{{"bb", "0,0,100,50"}, {"objects", QJsonArray{node}}};
    return {
        {"generation", options.graphGeneration >= 0 ? options.graphGeneration : state.generation},
        {"layout", layout}};
}

// Whether the request is answered with an error.
bool fails(const QString &method, const Options &options, const State &state) {
    if (method == "refresh")
        return options.refreshFails || refreshStep(options, state) != "ok";
    if (method == "graph")
        return options.graphFails;
    if (method == "open")
        return options.openFails || options.openFailsAt.contains(state.opens);
    return method == "fail";
}

// Counts the request and waits as the options ask.
void receive(const QString &method, const Options &options, State &state) {
    if (method == "open")
        ++state.opens;
    if (method == "refresh") {
        ++state.refreshes;
        QThread::msleep(options.refreshDelay);
    }
    if (method == "graph")
        QThread::msleep(options.graphDelay);
}

QJsonObject result(const QString &method, const QJsonObject &params, const Options &options,
                   State &state) {
    if (method == "open") {
        ++state.generation;
        return {{"snapshot", snapshot(state.generation, options, params)}};
    }
    if (method == "refresh")
        return {{"changed", false}};
    if (method == "graph")
        return graph(params, options, state);
    return {};
}

QJsonObject respond(const QJsonObject &request, const Options &options, State &state) {
    const auto method = request["method"].toString();
    receive(method, options, state);
    const bool reject = method == "reject"; // as the worker answers an unreadable frame
    const bool fail = reject || fails(method, options, state);
    QJsonObject response{{"protocol_version", method == "bad-version" ? 99 : 2},
                         {"id", reject ? QJsonValue::Null : request["id"]},
                         {"ok", !fail}};
    if (fail)
        response["error"] =
            QJsonObject{{"code", "example"}, {"message", errorMessage(method, options, state)}};
    else
        response["result"] = result(method, request["params"].toObject(), options, state);
    return response;
}

} // namespace

int main(int argc, char **argv) {
    QCoreApplication app(argc, argv);
    const auto options = parseOptions(QCoreApplication::arguments());
    State state;
    std::string line;
    while (std::getline(std::cin, line)) {
        const auto request = QJsonDocument::fromJson(QByteArray::fromStdString(line)).object();
        const auto bytes =
            QJsonDocument(respond(request, options, state)).toJson(QJsonDocument::Compact);
        std::cout << bytes.toStdString() << '\n' << std::flush;
    }
    return 0;
}
