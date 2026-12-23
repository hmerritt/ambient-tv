import { configureStore } from "@reduxjs/toolkit";
import { createLogger } from "redux-logger";

import rootReducer from "./reducers";

export const createStore = () =>
    configureStore({
        reducer: rootReducer,
        middleware: (getDefaultMiddleware) => {
            // Start with the default middleware (includes thunk)
            let middleware = getDefaultMiddleware();

            // Add redux-logger in development
            if (process.env.NODE_ENV === "development") {
                middleware = middleware.concat(createLogger({ collapsed: true }));
            }

            return middleware;
        }
    });
