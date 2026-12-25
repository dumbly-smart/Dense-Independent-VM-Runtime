args <- commandArgs(trailingOnly = TRUE)
if (length(args) != 2) {
  stop("usage: plot_divergence_sweep.R DATA.csv OUTPUT.svg")
}
data <- read.csv(args[[1]], stringsAsFactors = FALSE, na.strings = c("", "NA", "null"))
svg(args[[2]], width = 10.5, height = 7.5, pointsize = 11)
par(mfrow = c(2, 1), mar = c(3.5, 4.7, 3.2, 1.2), oma = c(1.4, 0, 2, 0))

draw_panel <- function(median, lower, upper, title, y_label, color, divisor = 1) {
  x <- data$percentage
  center <- as.numeric(data[[median]]) / divisor
  low <- as.numeric(data[[lower]]) / divisor
  high <- as.numeric(data[[upper]]) / divisor
  measured <- is.finite(center) & is.finite(low) & is.finite(high)
  y_values <- c(0, low[measured], high[measured])
  if (length(y_values) == 0 || !any(is.finite(y_values))) y_values <- c(-1, 1)
  limits <- range(y_values[is.finite(y_values)])
  padding <- max(diff(limits) * 0.18, 0.2)
  limits <- limits + c(-padding, padding)
  plot(x, center, type = "n", xlim = c(-4, 104), ylim = limits,
       xaxt = "n", xlab = "", ylab = y_label, main = title)
  abline(h = 0, col = "#777777", lty = 2)
  if (length(x) > 1) {
    for (i in seq_len(length(x) - 1)) {
      if (measured[[i]] && measured[[i + 1]]) {
        segments(x[[i]], center[[i]], x[[i + 1]], center[[i + 1]],
                 col = color, lwd = 1.5)
      }
    }
  }
  if (any(measured)) {
    segments(x[measured], low[measured], x[measured], high[measured],
             col = color, lwd = 2)
    points(x[measured], center[measured], pch = 19, col = color, cex = 1.1)
  }
  missing <- !measured
  if (any(missing)) {
    y_note <- limits[[1]] + diff(limits) * 0.12
    points(x[missing], rep(y_note, sum(missing)), pch = 4, col = "#B2182B", lwd = 1.5)
    labels <- ifelse(data$status[missing] == "failed", "failed", "not run")
    text(x[missing], rep(y_note, sum(missing)), labels, pos = 3,
         col = "#8B0000", cex = 0.8, xpd = NA)
  }
  axis(1, at = x, labels = paste0(x, "%"))
  box()
}

draw_panel(
  "anon_median_bytes", "anon_min_bytes", "anon_max_bytes",
  "Charged anonymous-memory growth difference",
  "Control minus KSM (MiB)", "#0072B2", 1024^2
)
draw_panel(
  "ram_pss_median_kib", "ram_pss_min_kib", "ram_pss_max_kib",
  "Clone RAM-mapping PSS difference",
  "Control minus KSM (KiB)", "#D55E00", 1
)
mtext("Whiskers show observed min–max across completed pairs; they are not confidence intervals.",
      side = 1, outer = TRUE, line = 0.2, cex = 0.8)
title("KSM divergence sweep: incomplete points remain marked", outer = TRUE, line = 0.5)
dev.off()
