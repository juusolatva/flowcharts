#include "chartsettings.h"

#include <QJsonArray>

namespace flowcharts {

QJsonObject ChartSettings::options() const {
    return {{"show_variables", variables},
            {"show_parameters", parameters},
            {"show_returns", returns},
            {"show_module", moduleChart},
            {"max_label_length", maxLabel}};
}

QJsonObject ChartSettings::openParams(const QStringList &paths) const {
    return {{"paths", QJsonArray::fromStringList(paths)},
            {"options", options()},
            {"exclude", QJsonArray::fromStringList(exclude)}};
}

QString excludeProblem(const QString &pattern) {
    // The CLI's rule: a pattern must still name something without its trailing slashes.
    QString name = pattern;
    while (name.endsWith('/'))
        name.chop(1);
    return name.isEmpty() ? QString("must name a file or directory, got '%1'").arg(pattern)
                          : QString();
}

} // namespace flowcharts
