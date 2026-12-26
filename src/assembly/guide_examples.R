local({
  staging <- commandArgs(trailingOnly = TRUE)[[1L]]
  request <- jsonlite::fromJSON(file.path(staging, "request.json"))
  if (!is.null(request$working_directory)) setwd(request$working_directory)
  checkout <- load_checkout(request$root, request$name, request$version)
  env <- new.env(parent = globalenv())
  stopifnot(file.create(file.path(staging, "ready")))
  results <- lapply(seq_along(request$blocks), function(i) {
    index <- i - 1L
    permit <- file.path(staging, sprintf("run-%d", index))
    while (!file.exists(permit)) Sys.sleep(0.01)
    events <- evaluate::evaluate(request$blocks[[i]], envir = env, stop_on_error = 2L, new_device = TRUE)
    outputs <- list()
    for (event in events) {
      if (inherits(event, "source")) next
      if (inherits(event, "warning") && !request$warnings[[i]]) next
      if (inherits(event, "message") && !request$messages[[i]]) next
      if (inherits(event, "recordedplot")) {
        file <- sprintf("figure-%d-%d.png", index, length(outputs))
        grDevices::png(file.path(staging, file),
                       width = request$plot_sizes[i, 1L], height = request$plot_sizes[i, 2L])
        grDevices::replayPlot(event)
        grDevices::dev.off()
        output <- list(type = "image", file = file)
      } else if (inherits(event, "condition")) {
        output <- list(type = "text", text = conditionMessage(event))
      } else if (is.character(event)) {
        output <- list(type = "text", text = paste(event, collapse = ""))
      } else {
        stop("Unsupported R guide output")
      }
      outputs[[length(outputs) + 1L]] <- output
    }
    stopifnot(file.create(file.path(staging, sprintf("done-%d", index))))
    outputs
  })
  checkout$verify()
  pkgload::unload(checkout$name)
  jsonlite::write_json(list(version = as.character(getRversion()), blocks = results),
                       file.path(staging, "results.json"), auto_unbox = TRUE)
})
