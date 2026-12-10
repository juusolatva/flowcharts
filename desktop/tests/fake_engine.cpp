// A protocol peer used only by QProcess integration tests.
//   --diagnostics-once   the first "open" snapshot carries one diagnostic message
//   --refresh-delay=MS   wait before answering "refresh"
//   --refresh-fails      answer "refresh" with an error
//   --open-fails         answer "open" with an error
//   --open-fails-at=N    answer the Nth "open" request with an error (repeatable)
//   --graph-delay=MS     wait before answering "graph"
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
    int refreshDelay = 0;
    int graphDelay = 0;
};

Options parseOptions(const QStringList &arguments) {
    Options options;
    options.diagnosticsOnce = arguments.contains("--diagnostics-once");
    options.refreshFails = arguments.contains("--refresh-fails");
    options.openFails = arguments.contains("--open-fails");
    options.reportCwd = arguments.contains("--report-cwd");
    options.reportOpen = arguments.contains("--report-open");
    for (const auto &argument : arguments) {
        if (argument.startsWith("--refresh-delay="))
            options.refreshDelay = argument.section('=', 1).toInt();
        if (argument.startsWith("--graph-delay="))
            options.graphDelay = argument.section('=', 1).toInt();
        if (argument.startsWith("--open-fails-at="))
            options.openFailsAt.append(argument.section('=', 1).toInt());
    }
    return options;
}

QString errorMessage(const QString &method) {
    if (method == "refresh")
        return "refresh failed";
    if (method == "open")
        return "open failed";
    return "recoverable";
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
                       {"entries", QJsonArray{}},
                       {"messages", messages},
                       {"documents", QJsonArray{}}};
}

struct State {
    int generation = 0; // successful opens
    int opens = 0;      // all opens
};

// Whether the request is answered with an error.
bool fails(const QString &method, const Options &options, const State &state) {
    if (method == "refresh")
        return options.refreshFails;
    if (method == "open")
        return options.openFails || options.openFailsAt.contains(state.opens);
    return method == "fail";
}

QJsonObject respond(const QJsonObject &request, const Options &options, State &state) {
    const auto method = request["method"].toString();
    if (method == "open")
        ++state.opens;
    if (method == "refresh" && options.refreshDelay > 0)
        QThread::msleep(options.refreshDelay);
    if (method == "graph" && options.graphDelay > 0)
        QThread::msleep(options.graphDelay);
    const bool reject = method == "reject"; // as the worker answers an unreadable frame
    const bool fail = reject || fails(method, options, state);
    QJsonObject response{{"protocol_version", method == "bad-version" ? 99 : 2},
                         {"id", reject ? QJsonValue::Null : request["id"]},
                         {"ok", !fail}};
    if (fail) {
        response["error"] = QJsonObject{{"code", "example"}, {"message", errorMessage(method)}};
    } else if (method == "open") {
        ++state.generation;
        response["result"] = QJsonObject{
            {"snapshot", snapshot(state.generation, options, request["params"].toObject())}};
    } else if (method == "refresh") {
        response["result"] = QJsonObject{{"changed", false}};
    } else {
        response["result"] = QJsonObject{};
    }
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
