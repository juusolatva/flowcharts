#pragma once

#include <QJsonObject>
#include <QStringList>

namespace flowcharts {

// The chart options and exclusions sent with "open", named after the explorer's flags.
struct ChartSettings {
    bool variables = false;
    bool parameters = true;
    bool returns = true;
    bool moduleChart = true;
    int maxLabel = 60;
    QStringList exclude;

    // The protocol's "options" object, keyed by the IR's ChartOptions fields.
    QJsonObject options() const;
    // The params of an "open" request for paths.
    QJsonObject openParams(const QStringList &paths) const;

    friend bool operator==(const ChartSettings &a, const ChartSettings &b) {
        return a.variables == b.variables && a.parameters == b.parameters &&
               a.returns == b.returns && a.moduleChart == b.moduleChart &&
               a.maxLabel == b.maxLabel && a.exclude == b.exclude;
    }
};

// Why an --exclude pattern cannot be used, as the CLI says it, or an empty string.
QString excludeProblem(const QString &pattern);

} // namespace flowcharts
