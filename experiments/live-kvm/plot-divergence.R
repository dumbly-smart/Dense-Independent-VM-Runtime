args <- commandArgs(trailingOnly = TRUE)
if (length(args) != 2) {
  stop("usage: plot-divergence.R DATA.csv OUTPUT.svg")
}
data <- read.csv(args[[1]], stringsAsFactors = FALSE)
if (nrow(data) != 6 || anyDuplicated(data$divergence_percent)) {
  stop("expected one row for each of six divergence percentages")
}
svg(args[[2]], width = 10.5, height = 7.5, pointsize = 11)
par(mfrow = c(2, 1), mar = c(3.5, 4.7, 3.2, 1.2), oma = c(1.2, 0, 2, 0))

draw_series <- function(y, title, y_label, color) {
  x <- data$divergence_percent
  values <- as.numeric(data[[y]])
  limits <- range(c(0, values), finite = TRUE)
  padding <- max(diff(limits) * 0.15, 1)
  limits <- limits + c(-padding, padding)
  plot(x, values, type = "o", pch = 19, lwd = 2, col = color,
       xlim = c(-4, 104), ylim = limits, xaxt = "n",
       xlab = "Requested clone A test-region divergence",
       ylab = y_label, main = title)
  axis(1, at = x, labels = paste0(x, "%"))
  abline(h = 0, col = "#777777", lty = 2)
  box()
}

draw_series("clone_pss_delta_kib", "Aggregate QEMU process PSS change",
            "After minus before divergence (KiB)", "#0072B2")
draw_series("clone_a_private_dirty_delta_kib", "Clone A template-RAM COW change",
            "Private_Dirty increase (KiB)", "#D55E00")
mtext("Single sequential samples; process PSS excludes complete host, KVM, and kernel memory",
      side = 1, outer = TRUE, line = 0.2, cex = 0.8)
title("Eight-clone COW divergence on QEMU 11.1.4", outer = TRUE, line = 0.5)
dev.off()
