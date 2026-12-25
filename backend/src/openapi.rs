// OpenAPI 3.1 document for the TosMerl external user-data API.
// Kept in sync with docs/openapi.yaml. Contains placeholders only; never embed
// real client IDs, tokens, passwords, or other secrets here.

use serde_json::Value;

const SPEC_JSON: &str = r#####"
{
  "openapi": "3.1.0",
  "info": {
    "title": "TosMerl External User Data API",
    "version": "0.1.0",
    "description": "Read and sync a TosMerl user's favorites, categories and watch progress.\n\nAll endpoints require a personal API token in `Authorization: Bearer <token>`. Tokens are\ncreated by the user in full mode or by the server commands in sync-only mode. Access is off by\ndefault for every user and is checked in PostgreSQL on every request. Website session\ncookies never authenticate this API.\n\nResponses contain IDs, media type and user data only. They do not proxy Simkl metadata and do\nnot call Simkl. All resource IDs are strings. All timestamps are RFC 3339 UTC.\n\nError responses use `{\"error\":{\"code\",\"message\",\"details\"}}`; `code` is the stable contract.\nLists use opaque cursor pagination (default 50, maximum 100), with inclusive `updated_since`\nand tombstones when `updated_since` is supplied.\n"
  },
  "servers": [
    {
      "url": "/api/v1",
      "description": "API path on the TosMerl server (full or sync-only mode)"
    }
  ],
  "tags": [
    {
      "name": "Server"
    },
    {
      "name": "Profile"
    },
    {
      "name": "Activities"
    },
    {
      "name": "Favorites"
    },
    {
      "name": "Categories"
    },
    {
      "name": "Progress"
    }
  ],
  "security": [
    {
      "bearerAuth": []
    }
  ],
  "paths": {
    "/server": {
      "get": {
        "tags": [
          "Server"
        ],
        "operationId": "getServer",
        "summary": "Server version, mode and limits",
        "description": "Requires a valid token; no scope is required.",
        "x-required-scopes": [],
        "x-codeSamples": [
          {
            "lang": "curl",
            "label": "cURL",
            "source": "# Any valid token; no scope required.\ncurl -fsS \\\n  -H \"Authorization: Bearer tml_EXAMPLE...\" \\\n  \"https://api.example.com/api/v1/server\""
          },
          {
            "lang": "javascript",
            "label": "JavaScript",
            "source": "// Any valid token; no scope required.\nconst TOKEN = 'tml_EXAMPLE...';\nconst BASE = 'https://api.example.com/api/v1';\nconst res = await fetch(`${BASE}/server`, {\n  headers: { Authorization: `Bearer ${TOKEN}`, Accept: 'application/json' },\n});\nconsole.log(await res.json());"
          }
        ],
        "responses": {
          "200": {
            "description": "Server information",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/ServerInfo"
                },
                "example": {
                  "name": "TosMerl",
                  "version": "0.1.0",
                  "mode": "full",
                  "features": {
                    "website": true,
                    "simkl": true,
                    "providers": true,
                    "admin_dashboard": true,
                    "external_api": true
                  },
                  "scopes": [
                    "profile:read",
                    "favorites:read",
                    "favorites:write",
                    "categories:read",
                    "categories:write",
                    "progress:read",
                    "progress:write"
                  ],
                  "limits": {
                    "limit_default": 50,
                    "limit_max": 100,
                    "batch_max": 100
                  }
                }
              }
            }
          },
          "401": {
            "$ref": "#/components/responses/Unauthorized"
          },
          "403": {
            "$ref": "#/components/responses/Forbidden"
          },
          "429": {
            "$ref": "#/components/responses/TooManyRequests"
          },
          "500": {
            "$ref": "#/components/responses/InternalError"
          }
        }
      }
    },
    "/me": {
      "get": {
        "tags": [
          "Profile"
        ],
        "operationId": "getMe",
        "summary": "Current user and token identity",
        "x-required-scopes": [
          "profile:read"
        ],
        "x-codeSamples": [
          {
            "lang": "curl",
            "label": "cURL",
            "source": "# Scope: profile:read\ncurl -fsS \\\n  -H \"Authorization: Bearer tml_EXAMPLE...\" \\\n  \"https://api.example.com/api/v1/me\""
          },
          {
            "lang": "javascript",
            "label": "JavaScript",
            "source": "// Scope: profile:read\nconst TOKEN = 'tml_EXAMPLE...';\nconst BASE = 'https://api.example.com/api/v1';\nconst res = await fetch(`${BASE}/me`, {\n  headers: { Authorization: `Bearer ${TOKEN}`, Accept: 'application/json' },\n});\nconsole.log(await res.json());"
          }
        ],
        "responses": {
          "200": {
            "description": "Authenticated user and token metadata",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/MeResponse"
                },
                "example": {
                  "user": {
                    "id": "00000000-0000-4000-8000-000000000001",
                    "username": "alice",
                    "locale": "en"
                  },
                  "token": {
                    "id": "00000000-0000-4000-8000-000000000004",
                    "name": "sync-client",
                    "scopes": [
                      "profile:read",
                      "favorites:read"
                    ],
                    "expires_at": "2027-03-22T12:00:00.000Z"
                  }
                }
              }
            }
          },
          "401": {
            "$ref": "#/components/responses/Unauthorized"
          },
          "403": {
            "$ref": "#/components/responses/Forbidden"
          },
          "429": {
            "$ref": "#/components/responses/TooManyRequests"
          },
          "500": {
            "$ref": "#/components/responses/InternalError"
          }
        }
      }
    },
    "/activities": {
      "get": {
        "tags": [
          "Activities"
        ],
        "operationId": "getActivities",
        "summary": "Last-changed timestamps for user data types",
        "description": "Requires a valid token; any scope is accepted (no read scope is required). Returns only\nresource sections permitted by the token's read scopes. Timestamps include tombstones. A\nwrite-only token receives only `server_time`. The example shows a token with all read\nscopes; a write-only token receives only `server_time`.\n",
        "x-required-scopes": [],
        "x-codeSamples": [
          {
            "lang": "curl",
            "label": "cURL",
            "source": "# Any valid token; sections appear only for read scopes held.\ncurl -fsS \\\n  -H \"Authorization: Bearer tml_EXAMPLE...\" \\\n  \"https://api.example.com/api/v1/activities\""
          },
          {
            "lang": "javascript",
            "label": "JavaScript",
            "source": "// Any valid token; sections appear only for read scopes held.\nconst TOKEN = 'tml_EXAMPLE...';\nconst BASE = 'https://api.example.com/api/v1';\nconst res = await fetch(`${BASE}/activities`, {\n  headers: { Authorization: `Bearer ${TOKEN}`, Accept: 'application/json' },\n});\nconsole.log(await res.json());"
          }
        ],
        "responses": {
          "200": {
            "description": "Last-changed timestamps",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/ActivitiesResponse"
                },
                "example": {
                  "server_time": "2026-12-22T12:00:00.000Z",
                  "favorites": {
                    "updated_at": "2026-12-22T11:59:10.125Z"
                  },
                  "categories": {
                    "updated_at": "2026-12-21T18:00:00.000Z"
                  },
                  "progress": {
                    "updated_at": null
                  }
                }
              }
            }
          },
          "401": {
            "$ref": "#/components/responses/Unauthorized"
          },
          "403": {
            "$ref": "#/components/responses/Forbidden"
          },
          "429": {
            "$ref": "#/components/responses/TooManyRequests"
          },
          "500": {
            "$ref": "#/components/responses/InternalError"
          }
        }
      }
    },
    "/favorites": {
      "get": {
        "tags": [
          "Favorites"
        ],
        "operationId": "listFavorites",
        "summary": "List favorites",
        "description": "Filters combine with AND. `category` must be an active category owned by the caller; it\ncannot be combined with `uncategorized=true`. When `updated_since` is supplied, deleted\nfavorites are included as tombstones in the ordered stream.\n",
        "x-required-scopes": [
          "favorites:read"
        ],
        "x-codeSamples": [
          {
            "lang": "curl",
            "label": "cURL",
            "source": "# Scope: favorites:read\ncurl -fsS -G \\\n  -H \"Authorization: Bearer tml_EXAMPLE...\" \\\n  --data-urlencode \"type=movie\" \\\n  --data-urlencode \"limit=50\" \\\n  --data-urlencode \"updated_since=2026-12-20T00:00:00.000Z\" \\\n  \"https://api.example.com/api/v1/favorites\""
          },
          {
            "lang": "javascript",
            "label": "JavaScript",
            "source": "// Scope: favorites:read\nconst TOKEN = 'tml_EXAMPLE...';\nconst BASE = 'https://api.example.com/api/v1';\nconst params = new URLSearchParams({\n  type: 'movie',\n  limit: '50',\n  updated_since: '2026-12-20T00:00:00.000Z',\n});\nconst res = await fetch(`${BASE}/favorites?${params}`, {\n  headers: { Authorization: `Bearer ${TOKEN}`, Accept: 'application/json' },\n});\nconsole.log(await res.json());"
          }
        ],
        "parameters": [
          {
            "name": "type",
            "in": "query",
            "required": false,
            "schema": {
              "$ref": "#/components/schemas/MediaType"
            }
          },
          {
            "name": "category",
            "in": "query",
            "required": false,
            "schema": {
              "type": "string",
              "format": "uuid"
            },
            "description": "Owned active category id."
          },
          {
            "name": "uncategorized",
            "in": "query",
            "required": false,
            "schema": {
              "type": "boolean"
            },
            "description": "True returns favorites with zero categories. Cannot combine with category."
          },
          {
            "$ref": "#/components/parameters/UpdatedSince"
          },
          {
            "$ref": "#/components/parameters/Limit"
          },
          {
            "$ref": "#/components/parameters/Cursor"
          }
        ],
        "responses": {
          "200": {
            "description": "Page of favorites and possible tombstones",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/FavoritePage"
                },
                "example": {
                  "items": [
                    {
                      "title_ref": "simkl:1959961",
                      "type": "movie",
                      "ids": {
                        "simkl": "1959961",
                        "imdb": "tt21357150",
                        "tmdb": "1003596"
                      },
                      "category_ids": [
                        "00000000-0000-4000-8000-000000000012"
                      ],
                      "created_at": "2026-12-20T10:00:00.000Z",
                      "updated_at": "2026-12-20T10:00:00.000Z"
                    }
                  ],
                  "next_cursor": null,
                  "has_more": false
                }
              }
            }
          },
          "400": {
            "$ref": "#/components/responses/BadRequest"
          },
          "401": {
            "$ref": "#/components/responses/Unauthorized"
          },
          "403": {
            "$ref": "#/components/responses/Forbidden"
          },
          "404": {
            "description": "Category filter does not exist or is not owned by the caller (`CATEGORY_NOT_FOUND`).",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/ErrorEnvelope"
                },
                "example": {
                  "error": {
                    "code": "CATEGORY_NOT_FOUND",
                    "message": "Category not found",
                    "details": null
                  }
                }
              }
            }
          },
          "429": {
            "$ref": "#/components/responses/TooManyRequests"
          },
          "500": {
            "$ref": "#/components/responses/InternalError"
          }
        }
      }
    },
    "/favorites/{title_ref}": {
      "parameters": [
        {
          "$ref": "#/components/parameters/TitleRefPath"
        }
      ],
      "put": {
        "tags": [
          "Favorites"
        ],
        "operationId": "putFavorite",
        "summary": "Create or confirm a favorite",
        "description": "Creates the favorite with the Default category when absent. If it already exists with the\nsame type, returns it unchanged without resetting its categories. A different type for an\nexisting title_ref returns 409 `TITLE_TYPE_CONFLICT`.\n",
        "x-required-scopes": [
          "favorites:write"
        ],
        "x-codeSamples": [
          {
            "lang": "curl",
            "label": "cURL",
            "source": "# Scope: favorites:write\ncurl -fsS -X PUT \\\n  -H \"Authorization: Bearer tml_EXAMPLE...\" \\\n  -H \"Content-Type: application/json\" \\\n  -d '{\"type\":\"movie\"}' \\\n  \"https://api.example.com/api/v1/favorites/simkl:1959961\""
          },
          {
            "lang": "javascript",
            "label": "JavaScript",
            "source": "// Scope: favorites:write\nconst TOKEN = 'tml_EXAMPLE...';\nconst BASE = 'https://api.example.com/api/v1';\nconst res = await fetch(`${BASE}/favorites/simkl:1959961`, {\n  method: 'PUT',\n  headers: {\n    Authorization: `Bearer ${TOKEN}`,\n    'Content-Type': 'application/json',\n  },\n  body: JSON.stringify({ type: 'movie' }),\n});\nconsole.log(await res.json());"
          }
        ],
        "requestBody": {
          "required": true,
          "content": {
            "application/json": {
              "schema": {
                "$ref": "#/components/schemas/FavoriteInput"
              },
              "example": {
                "type": "movie"
              }
            }
          }
        },
        "responses": {
          "200": {
            "description": "Favorite",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/Favorite"
                },
                "example": {
                  "title_ref": "simkl:1959961",
                  "type": "movie",
                  "ids": {
                    "simkl": "1959961",
                    "imdb": "tt21357150",
                    "tmdb": "1003596"
                  },
                  "category_ids": [
                    "00000000-0000-4000-8000-000000000012"
                  ],
                  "created_at": "2026-12-20T10:00:00.000Z",
                  "updated_at": "2026-12-20T10:00:00.000Z"
                }
              }
            }
          },
          "400": {
            "$ref": "#/components/responses/BadRequest"
          },
          "401": {
            "$ref": "#/components/responses/Unauthorized"
          },
          "403": {
            "$ref": "#/components/responses/Forbidden"
          },
          "409": {
            "$ref": "#/components/responses/Conflict"
          },
          "415": {
            "$ref": "#/components/responses/UnsupportedMediaType"
          },
          "422": {
            "$ref": "#/components/responses/ValidationError"
          },
          "429": {
            "$ref": "#/components/responses/TooManyRequests"
          },
          "500": {
            "$ref": "#/components/responses/InternalError"
          }
        }
      },
      "delete": {
        "tags": [
          "Favorites"
        ],
        "operationId": "deleteFavorite",
        "summary": "Remove a favorite",
        "description": "Removes the favorite and its category memberships; categories remain. A tombstone is recorded.",
        "x-required-scopes": [
          "favorites:write"
        ],
        "x-codeSamples": [
          {
            "lang": "curl",
            "label": "cURL",
            "source": "# Scope: favorites:write\ncurl -fsS -o /dev/null -X DELETE \\\n  -H \"Authorization: Bearer tml_EXAMPLE...\" \\\n  \"https://api.example.com/api/v1/favorites/simkl:1959961\""
          },
          {
            "lang": "javascript",
            "label": "JavaScript",
            "source": "// Scope: favorites:write\nconst TOKEN = 'tml_EXAMPLE...';\nconst BASE = 'https://api.example.com/api/v1';\nconst res = await fetch(`${BASE}/favorites/simkl:1959961`, {\n  method: 'DELETE',\n  headers: { Authorization: `Bearer ${TOKEN}` },\n});\nconsole.log(res.status);"
          }
        ],
        "responses": {
          "204": {
            "description": "Favorite removed"
          },
          "400": {
            "$ref": "#/components/responses/BadRequest"
          },
          "401": {
            "$ref": "#/components/responses/Unauthorized"
          },
          "403": {
            "$ref": "#/components/responses/Forbidden"
          },
          "404": {
            "description": "Favorite not found (`FAVORITE_NOT_FOUND`)",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/ErrorEnvelope"
                },
                "example": {
                  "error": {
                    "code": "FAVORITE_NOT_FOUND",
                    "message": "Favorite not found",
                    "details": null
                  }
                }
              }
            }
          },
          "429": {
            "$ref": "#/components/responses/TooManyRequests"
          },
          "500": {
            "$ref": "#/components/responses/InternalError"
          }
        }
      }
    },
    "/favorites/{title_ref}/categories": {
      "parameters": [
        {
          "$ref": "#/components/parameters/TitleRefPath"
        }
      ],
      "put": {
        "tags": [
          "Favorites"
        ],
        "operationId": "replaceFavoriteCategories",
        "summary": "Replace a favorite's category memberships",
        "description": "The favorite must exist. Replaces all memberships atomically; an empty array makes the\nfavorite uncategorized. Every category id must be active and owned by the caller, otherwise\nno change is applied and 404 `CATEGORY_NOT_FOUND` is returned.\n",
        "x-required-scopes": [
          "favorites:write"
        ],
        "x-codeSamples": [
          {
            "lang": "curl",
            "label": "cURL",
            "source": "# Scope: favorites:write\ncurl -fsS -X PUT \\\n  -H \"Authorization: Bearer tml_EXAMPLE...\" \\\n  -H \"Content-Type: application/json\" \\\n  -d '{\"category_ids\":[\"00000000-0000-4000-8000-000000000012\"]}' \\\n  \"https://api.example.com/api/v1/favorites/simkl:1959961/categories\""
          },
          {
            "lang": "javascript",
            "label": "JavaScript",
            "source": "// Scope: favorites:write\nconst TOKEN = 'tml_EXAMPLE...';\nconst BASE = 'https://api.example.com/api/v1';\nconst res = await fetch(`${BASE}/favorites/simkl:1959961/categories`, {\n  method: 'PUT',\n  headers: {\n    Authorization: `Bearer ${TOKEN}`,\n    'Content-Type': 'application/json',\n  },\n  body: JSON.stringify({\n    category_ids: ['00000000-0000-4000-8000-000000000012'],\n  }),\n});\nconsole.log(await res.json());"
          }
        ],
        "requestBody": {
          "required": true,
          "content": {
            "application/json": {
              "schema": {
                "$ref": "#/components/schemas/FavoriteCategoriesInput"
              },
              "example": {
                "category_ids": [
                  "00000000-0000-4000-8000-000000000012",
                  "00000000-0000-4000-8000-000000000013"
                ]
              }
            }
          }
        },
        "responses": {
          "200": {
            "description": "Updated favorite",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/Favorite"
                }
              }
            }
          },
          "400": {
            "$ref": "#/components/responses/BadRequest"
          },
          "401": {
            "$ref": "#/components/responses/Unauthorized"
          },
          "403": {
            "$ref": "#/components/responses/Forbidden"
          },
          "404": {
            "description": "Favorite or category not found (`FAVORITE_NOT_FOUND` or `CATEGORY_NOT_FOUND`)",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/ErrorEnvelope"
                }
              }
            }
          },
          "415": {
            "$ref": "#/components/responses/UnsupportedMediaType"
          },
          "422": {
            "$ref": "#/components/responses/ValidationError"
          },
          "429": {
            "$ref": "#/components/responses/TooManyRequests"
          },
          "500": {
            "$ref": "#/components/responses/InternalError"
          }
        }
      }
    },
    "/categories": {
      "get": {
        "tags": [
          "Categories"
        ],
        "operationId": "listCategories",
        "summary": "List categories",
        "description": "Includes the Default category. When updated_since is supplied, deleted categories are included as tombstones.",
        "x-required-scopes": [
          "categories:read"
        ],
        "x-codeSamples": [
          {
            "lang": "curl",
            "label": "cURL",
            "source": "# Scope: categories:read\ncurl -fsS -G \\\n  -H \"Authorization: Bearer tml_EXAMPLE...\" \\\n  --data-urlencode \"limit=50\" \\\n  --data-urlencode \"updated_since=2026-12-20T00:00:00.000Z\" \\\n  \"https://api.example.com/api/v1/categories\""
          },
          {
            "lang": "javascript",
            "label": "JavaScript",
            "source": "// Scope: categories:read\nconst TOKEN = 'tml_EXAMPLE...';\nconst BASE = 'https://api.example.com/api/v1';\nconst params = new URLSearchParams({\n  limit: '50',\n  updated_since: '2026-12-20T00:00:00.000Z',\n});\nconst res = await fetch(`${BASE}/categories?${params}`, {\n  headers: { Authorization: `Bearer ${TOKEN}`, Accept: 'application/json' },\n});\nconsole.log(await res.json());"
          }
        ],
        "parameters": [
          {
            "$ref": "#/components/parameters/UpdatedSince"
          },
          {
            "$ref": "#/components/parameters/Limit"
          },
          {
            "$ref": "#/components/parameters/Cursor"
          }
        ],
        "responses": {
          "200": {
            "description": "Page of categories and possible tombstones",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/CategoryPage"
                },
                "example": {
                  "items": [
                    {
                      "id": "00000000-0000-4000-8000-000000000011",
                      "name": "Default",
                      "is_default": true,
                      "sort_order": 0,
                      "created_at": "2026-12-20T09:00:00.000Z",
                      "updated_at": "2026-12-20T09:00:00.000Z"
                    },
                    {
                      "id": "00000000-0000-4000-8000-000000000012",
                      "name": "Watch later",
                      "is_default": false,
                      "sort_order": 1,
                      "created_at": "2026-12-20T10:00:00.000Z",
                      "updated_at": "2026-12-20T10:00:00.000Z"
                    }
                  ],
                  "next_cursor": null,
                  "has_more": false
                }
              }
            }
          },
          "400": {
            "$ref": "#/components/responses/BadRequest"
          },
          "401": {
            "$ref": "#/components/responses/Unauthorized"
          },
          "403": {
            "$ref": "#/components/responses/Forbidden"
          },
          "429": {
            "$ref": "#/components/responses/TooManyRequests"
          },
          "500": {
            "$ref": "#/components/responses/InternalError"
          }
        }
      },
      "post": {
        "tags": [
          "Categories"
        ],
        "operationId": "createCategory",
        "summary": "Create a category",
        "description": "Name is trimmed/NFC, 1–50 Unicode code points and unique per user ignoring case. Default\ncannot be duplicated. Maximum 100 active categories per user including Default. Supports\n`Idempotency-Key`.\n",
        "x-required-scopes": [
          "categories:write"
        ],
        "x-codeSamples": [
          {
            "lang": "curl",
            "label": "cURL",
            "source": "# Scope: categories:write\ncurl -fsS -X POST \\\n  -H \"Authorization: Bearer tml_EXAMPLE...\" \\\n  -H \"Content-Type: application/json\" \\\n  -H \"Idempotency-Key: category-watch-later-1\" \\\n  -d '{\"name\":\"Watch later\"}' \\\n  \"https://api.example.com/api/v1/categories\""
          },
          {
            "lang": "javascript",
            "label": "JavaScript",
            "source": "// Scope: categories:write\nconst TOKEN = 'tml_EXAMPLE...';\nconst BASE = 'https://api.example.com/api/v1';\nconst res = await fetch(`${BASE}/categories`, {\n  method: 'POST',\n  headers: {\n    Authorization: `Bearer ${TOKEN}`,\n    'Content-Type': 'application/json',\n    'Idempotency-Key': 'category-watch-later-1',\n  },\n  body: JSON.stringify({ name: 'Watch later' }),\n});\nconsole.log(await res.json());"
          }
        ],
        "parameters": [
          {
            "$ref": "#/components/parameters/IdempotencyKey"
          }
        ],
        "requestBody": {
          "required": true,
          "content": {
            "application/json": {
              "schema": {
                "$ref": "#/components/schemas/CategoryCreate"
              },
              "example": {
                "name": "Watch later"
              }
            }
          }
        },
        "responses": {
          "201": {
            "description": "Created category",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/Category"
                },
                "example": {
                  "id": "00000000-0000-4000-8000-000000000012",
                  "name": "Watch later",
                  "is_default": false,
                  "sort_order": 1,
                  "created_at": "2026-12-20T10:00:00.000Z",
                  "updated_at": "2026-12-20T10:00:00.000Z"
                }
              }
            }
          },
          "400": {
            "$ref": "#/components/responses/BadRequest"
          },
          "401": {
            "$ref": "#/components/responses/Unauthorized"
          },
          "403": {
            "$ref": "#/components/responses/Forbidden"
          },
          "409": {
            "description": "Duplicate category name or category limit reached (`CATEGORY_NAME_CONFLICT` or `CATEGORY_LIMIT_REACHED`)",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/ErrorEnvelope"
                }
              }
            }
          },
          "415": {
            "$ref": "#/components/responses/UnsupportedMediaType"
          },
          "422": {
            "$ref": "#/components/responses/ValidationError"
          },
          "429": {
            "$ref": "#/components/responses/TooManyRequests"
          },
          "500": {
            "$ref": "#/components/responses/InternalError"
          }
        }
      }
    },
    "/categories/{id}": {
      "parameters": [
        {
          "$ref": "#/components/parameters/CategoryIdPath"
        }
      ],
      "patch": {
        "tags": [
          "Categories"
        ],
        "operationId": "updateCategory",
        "summary": "Rename or reorder a category",
        "description": "At least one of name or sort_order is required. Default is immutable.",
        "x-required-scopes": [
          "categories:write"
        ],
        "x-codeSamples": [
          {
            "lang": "curl",
            "label": "cURL",
            "source": "# Scope: categories:write\ncurl -fsS -X PATCH \\\n  -H \"Authorization: Bearer tml_EXAMPLE...\" \\\n  -H \"Content-Type: application/json\" \\\n  -d '{\"name\":\"Later\",\"sort_order\":2}' \\\n  \"https://api.example.com/api/v1/categories/00000000-0000-4000-8000-000000000012\""
          },
          {
            "lang": "javascript",
            "label": "JavaScript",
            "source": "// Scope: categories:write\nconst TOKEN = 'tml_EXAMPLE...';\nconst BASE = 'https://api.example.com/api/v1';\nconst id = '00000000-0000-4000-8000-000000000012';\nconst res = await fetch(`${BASE}/categories/${id}`, {\n  method: 'PATCH',\n  headers: {\n    Authorization: `Bearer ${TOKEN}`,\n    'Content-Type': 'application/json',\n  },\n  body: JSON.stringify({ name: 'Later', sort_order: 2 }),\n});\nconsole.log(await res.json());"
          }
        ],
        "requestBody": {
          "required": true,
          "content": {
            "application/json": {
              "schema": {
                "$ref": "#/components/schemas/CategoryUpdate"
              },
              "example": {
                "name": "Later",
                "sort_order": 2
              }
            }
          }
        },
        "responses": {
          "200": {
            "description": "Updated category",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/Category"
                }
              }
            }
          },
          "400": {
            "$ref": "#/components/responses/BadRequest"
          },
          "401": {
            "$ref": "#/components/responses/Unauthorized"
          },
          "403": {
            "description": "Default category is immutable (`CATEGORY_DEFAULT_IMMUTABLE`)",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/ErrorEnvelope"
                },
                "example": {
                  "error": {
                    "code": "CATEGORY_DEFAULT_IMMUTABLE",
                    "message": "The Default category cannot be renamed, reordered or deleted",
                    "details": null
                  }
                }
              }
            }
          },
          "404": {
            "$ref": "#/components/responses/NotFound"
          },
          "409": {
            "$ref": "#/components/responses/Conflict"
          },
          "415": {
            "$ref": "#/components/responses/UnsupportedMediaType"
          },
          "422": {
            "$ref": "#/components/responses/ValidationError"
          },
          "429": {
            "$ref": "#/components/responses/TooManyRequests"
          },
          "500": {
            "$ref": "#/components/responses/InternalError"
          }
        }
      },
      "delete": {
        "tags": [
          "Categories"
        ],
        "operationId": "deleteCategory",
        "summary": "Delete a custom category",
        "description": "Removes memberships and bumps affected favorites' updated_at; favorites are never deleted. Default is immutable. A tombstone is recorded.",
        "x-required-scopes": [
          "categories:write"
        ],
        "x-codeSamples": [
          {
            "lang": "curl",
            "label": "cURL",
            "source": "# Scope: categories:write\ncurl -fsS -o /dev/null -X DELETE \\\n  -H \"Authorization: Bearer tml_EXAMPLE...\" \\\n  \"https://api.example.com/api/v1/categories/00000000-0000-4000-8000-000000000012\""
          },
          {
            "lang": "javascript",
            "label": "JavaScript",
            "source": "// Scope: categories:write\nconst TOKEN = 'tml_EXAMPLE...';\nconst BASE = 'https://api.example.com/api/v1';\nconst id = '00000000-0000-4000-8000-000000000012';\nconst res = await fetch(`${BASE}/categories/${id}`, {\n  method: 'DELETE',\n  headers: { Authorization: `Bearer ${TOKEN}` },\n});\nconsole.log(res.status);"
          }
        ],
        "responses": {
          "204": {
            "description": "Category deleted"
          },
          "401": {
            "$ref": "#/components/responses/Unauthorized"
          },
          "403": {
            "description": "Default category is immutable (`CATEGORY_DEFAULT_IMMUTABLE`)",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/ErrorEnvelope"
                }
              }
            }
          },
          "404": {
            "$ref": "#/components/responses/NotFound"
          },
          "429": {
            "$ref": "#/components/responses/TooManyRequests"
          },
          "500": {
            "$ref": "#/components/responses/InternalError"
          }
        }
      }
    },
    "/progress": {
      "get": {
        "tags": [
          "Progress"
        ],
        "operationId": "listProgress",
        "summary": "List watch progress",
        "description": "Filters combine with AND. When updated_since is supplied, deleted items are included as tombstones.",
        "x-required-scopes": [
          "progress:read"
        ],
        "x-codeSamples": [
          {
            "lang": "curl",
            "label": "cURL",
            "source": "# Scope: progress:read\ncurl -fsS -G \\\n  -H \"Authorization: Bearer tml_EXAMPLE...\" \\\n  --data-urlencode \"title_ref=simkl:12345\" \\\n  --data-urlencode \"limit=50\" \\\n  --data-urlencode \"updated_since=2026-12-20T00:00:00.000Z\" \\\n  \"https://api.example.com/api/v1/progress\""
          },
          {
            "lang": "javascript",
            "label": "JavaScript",
            "source": "// Scope: progress:read\nconst TOKEN = 'tml_EXAMPLE...';\nconst BASE = 'https://api.example.com/api/v1';\nconst params = new URLSearchParams({\n  title_ref: 'simkl:12345',\n  limit: '50',\n  updated_since: '2026-12-20T00:00:00.000Z',\n});\nconst res = await fetch(`${BASE}/progress?${params}`, {\n  headers: { Authorization: `Bearer ${TOKEN}`, Accept: 'application/json' },\n});\nconsole.log(await res.json());"
          }
        ],
        "parameters": [
          {
            "name": "type",
            "in": "query",
            "required": false,
            "schema": {
              "$ref": "#/components/schemas/MediaType"
            }
          },
          {
            "name": "title_ref",
            "in": "query",
            "required": false,
            "schema": {
              "$ref": "#/components/schemas/TitleRef"
            }
          },
          {
            "name": "watched",
            "in": "query",
            "required": false,
            "schema": {
              "type": "boolean"
            }
          },
          {
            "$ref": "#/components/parameters/UpdatedSince"
          },
          {
            "$ref": "#/components/parameters/Limit"
          },
          {
            "$ref": "#/components/parameters/Cursor"
          }
        ],
        "responses": {
          "200": {
            "description": "Page of progress items and possible tombstones",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/ProgressPage"
                },
                "example": {
                  "items": [
                    {
                      "id": "00000000-0000-4000-8000-000000000034",
                      "title_ref": "simkl:12345",
                      "type": "tv",
                      "ids": {
                        "simkl": "12345"
                      },
                      "season": 1,
                      "episode": 2,
                      "position_seconds": 1234.5,
                      "duration_seconds": 2700,
                      "watched": false,
                      "client_updated_at": "2026-12-22T11:58:00.000Z",
                      "created_at": "2026-12-21T20:00:00.000Z",
                      "updated_at": "2026-12-22T11:58:00.250Z"
                    }
                  ],
                  "next_cursor": null,
                  "has_more": false
                }
              }
            }
          },
          "400": {
            "$ref": "#/components/responses/BadRequest"
          },
          "401": {
            "$ref": "#/components/responses/Unauthorized"
          },
          "403": {
            "$ref": "#/components/responses/Forbidden"
          },
          "429": {
            "$ref": "#/components/responses/TooManyRequests"
          },
          "500": {
            "$ref": "#/components/responses/InternalError"
          }
        }
      },
      "put": {
        "tags": [
          "Progress"
        ],
        "operationId": "putProgress",
        "summary": "Create or update one progress item",
        "description": "Keyed by user, title_ref, season and episode. A stale client_updated_at is ignored and\nreturns HTTP 200 with applied=false and the current progress. Watched is true at 90% of\nknown duration or when explicitly true.\n",
        "x-required-scopes": [
          "progress:write"
        ],
        "x-codeSamples": [
          {
            "lang": "curl",
            "label": "cURL",
            "source": "# Scope: progress:write\ncurl -fsS -X PUT \\\n  -H \"Authorization: Bearer tml_EXAMPLE...\" \\\n  -H \"Content-Type: application/json\" \\\n  -d '{\n    \"title_ref\":\"simkl:12345\",\"type\":\"tv\",\"season\":1,\"episode\":2,\n    \"position_seconds\":1234.5,\"duration_seconds\":2700,\n    \"client_updated_at\":\"2026-12-22T11:58:00.000Z\"\n  }' \\\n  \"https://api.example.com/api/v1/progress\""
          },
          {
            "lang": "javascript",
            "label": "JavaScript",
            "source": "// Scope: progress:write\nconst TOKEN = 'tml_EXAMPLE...';\nconst BASE = 'https://api.example.com/api/v1';\nconst res = await fetch(`${BASE}/progress`, {\n  method: 'PUT',\n  headers: {\n    Authorization: `Bearer ${TOKEN}`,\n    'Content-Type': 'application/json',\n  },\n  body: JSON.stringify({\n    title_ref: 'simkl:12345', type: 'tv', season: 1, episode: 2,\n    position_seconds: 1234.5, duration_seconds: 2700,\n    client_updated_at: '2026-12-22T11:58:00.000Z',\n  }),\n});\nconsole.log(await res.json());"
          }
        ],
        "requestBody": {
          "required": true,
          "content": {
            "application/json": {
              "schema": {
                "$ref": "#/components/schemas/ProgressInput"
              },
              "example": {
                "title_ref": "simkl:12345",
                "type": "tv",
                "season": 1,
                "episode": 2,
                "position_seconds": 1234.5,
                "duration_seconds": 2700,
                "watched": false,
                "client_updated_at": "2026-12-22T11:58:00.000Z"
              }
            }
          }
        },
        "responses": {
          "200": {
            "description": "Update result and current progress",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/ProgressUpdateResponse"
                },
                "example": {
                  "applied": true,
                  "progress": {
                    "id": "00000000-0000-4000-8000-000000000034",
                    "title_ref": "simkl:12345",
                    "type": "tv",
                    "ids": {
                      "simkl": "12345"
                    },
                    "season": 1,
                    "episode": 2,
                    "position_seconds": 1234.5,
                    "duration_seconds": 2700,
                    "watched": false,
                    "client_updated_at": "2026-12-22T11:58:00.000Z",
                    "created_at": "2026-12-21T20:00:00.000Z",
                    "updated_at": "2026-12-22T11:58:00.250Z"
                  }
                }
              }
            }
          },
          "400": {
            "$ref": "#/components/responses/BadRequest"
          },
          "401": {
            "$ref": "#/components/responses/Unauthorized"
          },
          "403": {
            "$ref": "#/components/responses/Forbidden"
          },
          "409": {
            "description": "Existing title_ref has a conflicting media type (`TITLE_TYPE_CONFLICT`)",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/ErrorEnvelope"
                }
              }
            }
          },
          "415": {
            "$ref": "#/components/responses/UnsupportedMediaType"
          },
          "422": {
            "$ref": "#/components/responses/ValidationError"
          },
          "429": {
            "$ref": "#/components/responses/TooManyRequests"
          },
          "500": {
            "$ref": "#/components/responses/InternalError"
          }
        }
      }
    },
    "/progress/batch": {
      "post": {
        "tags": [
          "Progress"
        ],
        "operationId": "batchProgress",
        "summary": "Upsert up to 100 progress items",
        "description": "Each valid item applies independently; invalid items are reported per item and no valid\nitem is rolled back. Body limit is 256 KiB. Supports Idempotency-Key.\n",
        "x-required-scopes": [
          "progress:write"
        ],
        "x-codeSamples": [
          {
            "lang": "curl",
            "label": "cURL",
            "source": "# Scope: progress:write\ncurl -fsS -X POST \\\n  -H \"Authorization: Bearer tml_EXAMPLE...\" \\\n  -H \"Content-Type: application/json\" \\\n  -H \"Idempotency-Key: batch-2026-12-22-001\" \\\n  -d '{\n    \"items\":[{\n      \"title_ref\":\"simkl:12345\",\"type\":\"tv\",\"season\":1,\"episode\":2,\n      \"position_seconds\":1234.5,\"duration_seconds\":2700,\n      \"client_updated_at\":\"2026-12-22T11:58:00.000Z\"\n    }]\n  }' \\\n  \"https://api.example.com/api/v1/progress/batch\""
          },
          {
            "lang": "javascript",
            "label": "JavaScript",
            "source": "// Scope: progress:write\nconst TOKEN = 'tml_EXAMPLE...';\nconst BASE = 'https://api.example.com/api/v1';\nconst res = await fetch(`${BASE}/progress/batch`, {\n  method: 'POST',\n  headers: {\n    Authorization: `Bearer ${TOKEN}`,\n    'Content-Type': 'application/json',\n    'Idempotency-Key': 'batch-2026-12-22-001',\n  },\n  body: JSON.stringify({\n    items: [{\n      title_ref: 'simkl:12345', type: 'tv', season: 1, episode: 2,\n      position_seconds: 1234.5, duration_seconds: 2700,\n      client_updated_at: '2026-12-22T11:58:00.000Z',\n    }],\n  }),\n});\nconsole.log(await res.json());"
          }
        ],
        "parameters": [
          {
            "$ref": "#/components/parameters/IdempotencyKey"
          }
        ],
        "requestBody": {
          "required": true,
          "content": {
            "application/json": {
              "schema": {
                "$ref": "#/components/schemas/ProgressBatchInput"
              },
              "example": {
                "items": [
                  {
                    "title_ref": "simkl:12345",
                    "type": "tv",
                    "season": 1,
                    "episode": 2,
                    "position_seconds": 1234.5,
                    "duration_seconds": 2700,
                    "client_updated_at": "2026-12-22T11:58:00.000Z"
                  }
                ]
              }
            }
          }
        },
        "responses": {
          "200": {
            "description": "Per-item results and summary",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/ProgressBatchResponse"
                },
                "example": {
                  "results": [
                    {
                      "index": 0,
                      "outcome": "applied",
                      "progress": {
                        "id": "00000000-0000-4000-8000-000000000034",
                        "title_ref": "simkl:12345",
                        "type": "tv",
                        "ids": {
                          "simkl": "12345"
                        },
                        "season": 1,
                        "episode": 2,
                        "position_seconds": 1234.5,
                        "duration_seconds": 2700,
                        "watched": false,
                        "client_updated_at": "2026-12-22T11:58:00.000Z",
                        "created_at": "2026-12-21T20:00:00.000Z",
                        "updated_at": "2026-12-22T11:58:00.250Z"
                      }
                    }
                  ],
                  "summary": {
                    "total": 1,
                    "applied": 1,
                    "ignored": 0,
                    "invalid": 0
                  }
                }
              }
            }
          },
          "400": {
            "$ref": "#/components/responses/BadRequest"
          },
          "401": {
            "$ref": "#/components/responses/Unauthorized"
          },
          "403": {
            "$ref": "#/components/responses/Forbidden"
          },
          "413": {
            "$ref": "#/components/responses/PayloadTooLarge"
          },
          "415": {
            "$ref": "#/components/responses/UnsupportedMediaType"
          },
          "422": {
            "$ref": "#/components/responses/ValidationError"
          },
          "429": {
            "$ref": "#/components/responses/TooManyRequests"
          },
          "500": {
            "$ref": "#/components/responses/InternalError"
          }
        }
      }
    },
    "/progress/{id}": {
      "parameters": [
        {
          "$ref": "#/components/parameters/ProgressIdPath"
        }
      ],
      "delete": {
        "tags": [
          "Progress"
        ],
        "operationId": "deleteProgress",
        "summary": "Delete one progress item",
        "description": "Deletes only the caller's item and records a tombstone. Absent or foreign ids return 404 PROGRESS_NOT_FOUND.",
        "x-required-scopes": [
          "progress:write"
        ],
        "x-codeSamples": [
          {
            "lang": "curl",
            "label": "cURL",
            "source": "# Scope: progress:write\ncurl -fsS -o /dev/null -X DELETE \\\n  -H \"Authorization: Bearer tml_EXAMPLE...\" \\\n  \"https://api.example.com/api/v1/progress/00000000-0000-4000-8000-000000000034\""
          },
          {
            "lang": "javascript",
            "label": "JavaScript",
            "source": "// Scope: progress:write\nconst TOKEN = 'tml_EXAMPLE...';\nconst BASE = 'https://api.example.com/api/v1';\nconst id = '00000000-0000-4000-8000-000000000034';\nconst res = await fetch(`${BASE}/progress/${id}`, {\n  method: 'DELETE',\n  headers: { Authorization: `Bearer ${TOKEN}` },\n});\nconsole.log(res.status);"
          }
        ],
        "responses": {
          "204": {
            "description": "Progress item deleted"
          },
          "401": {
            "$ref": "#/components/responses/Unauthorized"
          },
          "403": {
            "$ref": "#/components/responses/Forbidden"
          },
          "404": {
            "description": "Progress item not found (`PROGRESS_NOT_FOUND`)",
            "content": {
              "application/json": {
                "schema": {
                  "$ref": "#/components/schemas/ErrorEnvelope"
                },
                "example": {
                  "error": {
                    "code": "PROGRESS_NOT_FOUND",
                    "message": "Progress item not found",
                    "details": null
                  }
                }
              }
            }
          },
          "429": {
            "$ref": "#/components/responses/TooManyRequests"
          },
          "500": {
            "$ref": "#/components/responses/InternalError"
          }
        }
      }
    }
  },
  "components": {
    "securitySchemes": {
      "bearerAuth": {
        "type": "http",
        "scheme": "bearer",
        "bearerFormat": "tml_<43 base64url characters>",
        "description": "Personal API token shown once at creation. Send exactly one header:\n`Authorization: Bearer tml_...`. Never put tokens in URLs. Website cookies are ignored.\n"
      }
    },
    "parameters": {
      "Limit": {
        "name": "limit",
        "in": "query",
        "required": false,
        "description": "Page size. Default 50, maximum 100.",
        "schema": {
          "type": "integer",
          "minimum": 1,
          "maximum": 100,
          "default": 50
        }
      },
      "Cursor": {
        "name": "cursor",
        "in": "query",
        "required": false,
        "description": "Opaque cursor from the previous page's next_cursor. Do not construct manually.",
        "schema": {
          "type": "string"
        }
      },
      "UpdatedSince": {
        "name": "updated_since",
        "in": "query",
        "required": false,
        "description": "Inclusive lower bound on updated_at (RFC 3339). When supplied, deleted items are included\nas tombstones in the same ordered stream.\n",
        "schema": {
          "type": "string",
          "format": "date-time"
        }
      },
      "IdempotencyKey": {
        "name": "Idempotency-Key",
        "in": "header",
        "required": false,
        "description": "Optional key for POST requests. 1–128 characters from [A-Za-z0-9._:-]. Replaying the same\nkey and body within 24 hours returns the stored response with Idempotency-Replayed: true.\n",
        "schema": {
          "type": "string",
          "pattern": "^[A-Za-z0-9._:-]{1,128}$"
        }
      },
      "TitleRefPath": {
        "name": "title_ref",
        "in": "path",
        "required": true,
        "description": "Canonical media reference, currently simkl:<positive integer>.",
        "schema": {
          "$ref": "#/components/schemas/TitleRef"
        }
      },
      "CategoryIdPath": {
        "name": "id",
        "in": "path",
        "required": true,
        "schema": {
          "type": "string",
          "format": "uuid"
        }
      },
      "ProgressIdPath": {
        "name": "id",
        "in": "path",
        "required": true,
        "schema": {
          "type": "string",
          "format": "uuid"
        }
      }
    },
    "responses": {
      "BadRequest": {
        "description": "Malformed request/query/cursor/title_ref or idempotency key",
        "content": {
          "application/json": {
            "schema": {
              "$ref": "#/components/schemas/ErrorEnvelope"
            },
            "example": {
              "error": {
                "code": "INVALID_QUERY",
                "message": "One or more query parameters are invalid",
                "details": {
                  "field": "limit"
                }
              }
            }
          }
        }
      },
      "Unauthorized": {
        "description": "Missing, invalid, expired or revoked bearer token",
        "content": {
          "application/json": {
            "schema": {
              "$ref": "#/components/schemas/ErrorEnvelope"
            },
            "example": {
              "error": {
                "code": "TOKEN_MISSING",
                "message": "Bearer token required",
                "details": null
              }
            }
          }
        }
      },
      "Forbidden": {
        "description": "API access disabled, user disabled, missing scope, or disallowed Origin",
        "content": {
          "application/json": {
            "schema": {
              "$ref": "#/components/schemas/ErrorEnvelope"
            },
            "example": {
              "error": {
                "code": "INSUFFICIENT_SCOPE",
                "message": "Token does not have the required scope",
                "details": {
                  "required_scope": "favorites:write"
                }
              }
            }
          }
        }
      },
      "NotFound": {
        "description": "Resource not found",
        "content": {
          "application/json": {
            "schema": {
              "$ref": "#/components/schemas/ErrorEnvelope"
            },
            "example": {
              "error": {
                "code": "CATEGORY_NOT_FOUND",
                "message": "Category not found",
                "details": null
              }
            }
          }
        }
      },
      "Conflict": {
        "description": "Conflicting resource state or idempotency key",
        "content": {
          "application/json": {
            "schema": {
              "$ref": "#/components/schemas/ErrorEnvelope"
            },
            "example": {
              "error": {
                "code": "TITLE_TYPE_CONFLICT",
                "message": "Existing title has a different media type",
                "details": null
              }
            }
          }
        }
      },
      "ValidationError": {
        "description": "Request field validation failed",
        "content": {
          "application/json": {
            "schema": {
              "$ref": "#/components/schemas/ErrorEnvelope"
            },
            "example": {
              "error": {
                "code": "VALIDATION_ERROR",
                "message": "Request validation failed",
                "details": {
                  "field": "type"
                }
              }
            }
          }
        }
      },
      "TooManyRequests": {
        "description": "Rate limited; retry after Retry-After seconds",
        "headers": {
          "Retry-After": {
            "description": "Integer seconds to wait before retrying.",
            "schema": {
              "type": "integer",
              "minimum": 1
            }
          }
        },
        "content": {
          "application/json": {
            "schema": {
              "$ref": "#/components/schemas/ErrorEnvelope"
            },
            "example": {
              "error": {
                "code": "RATE_LIMITED",
                "message": "Rate limit exceeded",
                "details": {
                  "retry_after_seconds": 12
                }
              }
            }
          }
        }
      },
      "PayloadTooLarge": {
        "description": "Request body exceeds the limit",
        "content": {
          "application/json": {
            "schema": {
              "$ref": "#/components/schemas/ErrorEnvelope"
            },
            "example": {
              "error": {
                "code": "PAYLOAD_TOO_LARGE",
                "message": "Request body too large",
                "details": null
              }
            }
          }
        }
      },
      "UnsupportedMediaType": {
        "description": "Content-Type must be application/json",
        "content": {
          "application/json": {
            "schema": {
              "$ref": "#/components/schemas/ErrorEnvelope"
            },
            "example": {
              "error": {
                "code": "UNSUPPORTED_MEDIA_TYPE",
                "message": "Content-Type must be application/json",
                "details": null
              }
            }
          }
        }
      },
      "InternalError": {
        "description": "Internal server error without sensitive details",
        "content": {
          "application/json": {
            "schema": {
              "$ref": "#/components/schemas/ErrorEnvelope"
            },
            "example": {
              "error": {
                "code": "INTERNAL_ERROR",
                "message": "Internal server error",
                "details": null
              }
            }
          }
        }
      }
    },
    "schemas": {
      "Scope": {
        "type": "string",
        "enum": [
          "profile:read",
          "favorites:read",
          "favorites:write",
          "categories:read",
          "categories:write",
          "progress:read",
          "progress:write"
        ]
      },
      "MediaType": {
        "type": "string",
        "enum": [
          "movie",
          "tv",
          "anime"
        ]
      },
      "TitleRef": {
        "type": "string",
        "pattern": "^simkl:[1-9][0-9]{0,18}$",
        "description": "Canonical title reference, currently simkl:<positive integer without leading zeros>."
      },
      "Ids": {
        "type": "object",
        "required": [
          "simkl"
        ],
        "properties": {
          "simkl": {
            "type": "string"
          },
          "imdb": {
            "type": "string"
          },
          "tmdb": {
            "type": "string"
          },
          "tvdb": {
            "type": "string"
          },
          "mal": {
            "type": "string"
          },
          "anilist": {
            "type": "string"
          }
        },
        "additionalProperties": {
          "type": "string"
        },
        "description": "Known IDs only; no metadata. Sync-only mode returns only simkl."
      },
      "ErrorEnvelope": {
        "type": "object",
        "required": [
          "error"
        ],
        "additionalProperties": false,
        "properties": {
          "error": {
            "$ref": "#/components/schemas/Error"
          }
        }
      },
      "Error": {
        "type": "object",
        "required": [
          "code",
          "message",
          "details"
        ],
        "additionalProperties": false,
        "properties": {
          "code": {
            "type": "string",
            "description": "Stable uppercase error code."
          },
          "message": {
            "type": "string",
            "description": "Developer-facing English fallback, not localizable UI copy."
          },
          "details": {
            "description": "Structured details, field errors or null."
          }
        }
      },
      "ServerInfo": {
        "type": "object",
        "required": [
          "name",
          "version",
          "mode",
          "features",
          "scopes",
          "limits"
        ],
        "additionalProperties": false,
        "properties": {
          "name": {
            "type": "string",
            "const": "TosMerl"
          },
          "version": {
            "type": "string"
          },
          "mode": {
            "type": "string",
            "enum": [
              "full",
              "sync-only"
            ]
          },
          "features": {
            "type": "object",
            "required": [
              "website",
              "simkl",
              "providers",
              "admin_dashboard",
              "external_api"
            ],
            "additionalProperties": false,
            "properties": {
              "website": {
                "type": "boolean"
              },
              "simkl": {
                "type": "boolean"
              },
              "providers": {
                "type": "boolean"
              },
              "admin_dashboard": {
                "type": "boolean"
              },
              "external_api": {
                "type": "boolean"
              }
            }
          },
          "scopes": {
            "type": "array",
            "items": {
              "$ref": "#/components/schemas/Scope"
            }
          },
          "limits": {
            "type": "object",
            "required": [
              "limit_default",
              "limit_max",
              "batch_max"
            ],
            "additionalProperties": false,
            "properties": {
              "limit_default": {
                "type": "integer",
                "const": 50
              },
              "limit_max": {
                "type": "integer",
                "const": 100
              },
              "batch_max": {
                "type": "integer",
                "const": 100
              }
            }
          }
        }
      },
      "MeResponse": {
        "type": "object",
        "required": [
          "user",
          "token"
        ],
        "additionalProperties": false,
        "properties": {
          "user": {
            "type": "object",
            "required": [
              "id",
              "username",
              "locale"
            ],
            "additionalProperties": false,
            "properties": {
              "id": {
                "type": "string",
                "format": "uuid"
              },
              "username": {
                "type": "string"
              },
              "locale": {
                "type": "string",
                "enum": [
                  "en",
                  "km"
                ]
              }
            }
          },
          "token": {
            "type": "object",
            "required": [
              "id",
              "name",
              "scopes",
              "expires_at"
            ],
            "additionalProperties": false,
            "properties": {
              "id": {
                "type": "string",
                "format": "uuid"
              },
              "name": {
                "type": "string"
              },
              "scopes": {
                "type": "array",
                "items": {
                  "$ref": "#/components/schemas/Scope"
                }
              },
              "expires_at": {
                "type": "string",
                "format": "date-time"
              }
            }
          }
        }
      },
      "ActivitySection": {
        "type": "object",
        "required": [
          "updated_at"
        ],
        "additionalProperties": false,
        "properties": {
          "updated_at": {
            "type": [
              "string",
              "null"
            ],
            "format": "date-time"
          }
        }
      },
      "ActivitiesResponse": {
        "type": "object",
        "required": [
          "server_time"
        ],
        "additionalProperties": false,
        "properties": {
          "server_time": {
            "type": "string",
            "format": "date-time"
          },
          "favorites": {
            "$ref": "#/components/schemas/ActivitySection"
          },
          "categories": {
            "$ref": "#/components/schemas/ActivitySection"
          },
          "progress": {
            "$ref": "#/components/schemas/ActivitySection"
          }
        }
      },
      "Favorite": {
        "type": "object",
        "required": [
          "title_ref",
          "type",
          "ids",
          "category_ids",
          "created_at",
          "updated_at"
        ],
        "additionalProperties": false,
        "properties": {
          "title_ref": {
            "$ref": "#/components/schemas/TitleRef"
          },
          "type": {
            "$ref": "#/components/schemas/MediaType"
          },
          "ids": {
            "$ref": "#/components/schemas/Ids"
          },
          "category_ids": {
            "type": "array",
            "maxItems": 100,
            "uniqueItems": true,
            "items": {
              "type": "string",
              "format": "uuid"
            }
          },
          "created_at": {
            "type": "string",
            "format": "date-time"
          },
          "updated_at": {
            "type": "string",
            "format": "date-time"
          }
        }
      },
      "FavoriteTombstone": {
        "type": "object",
        "required": [
          "title_ref",
          "type",
          "deleted",
          "deleted_at",
          "updated_at"
        ],
        "additionalProperties": false,
        "properties": {
          "title_ref": {
            "$ref": "#/components/schemas/TitleRef"
          },
          "type": {
            "$ref": "#/components/schemas/MediaType"
          },
          "deleted": {
            "const": true
          },
          "deleted_at": {
            "type": "string",
            "format": "date-time"
          },
          "updated_at": {
            "type": "string",
            "format": "date-time"
          }
        }
      },
      "FavoriteItem": {
        "oneOf": [
          {
            "$ref": "#/components/schemas/Favorite"
          },
          {
            "$ref": "#/components/schemas/FavoriteTombstone"
          }
        ]
      },
      "FavoriteInput": {
        "type": "object",
        "required": [
          "type"
        ],
        "additionalProperties": false,
        "properties": {
          "type": {
            "$ref": "#/components/schemas/MediaType"
          }
        }
      },
      "FavoriteCategoriesInput": {
        "type": "object",
        "required": [
          "category_ids"
        ],
        "additionalProperties": false,
        "properties": {
          "category_ids": {
            "type": "array",
            "maxItems": 100,
            "uniqueItems": true,
            "items": {
              "type": "string",
              "format": "uuid"
            }
          }
        }
      },
      "FavoritePage": {
        "type": "object",
        "required": [
          "items",
          "next_cursor",
          "has_more"
        ],
        "additionalProperties": false,
        "properties": {
          "items": {
            "type": "array",
            "items": {
              "$ref": "#/components/schemas/FavoriteItem"
            }
          },
          "next_cursor": {
            "type": [
              "string",
              "null"
            ]
          },
          "has_more": {
            "type": "boolean"
          }
        }
      },
      "Category": {
        "type": "object",
        "required": [
          "id",
          "name",
          "is_default",
          "sort_order",
          "created_at",
          "updated_at"
        ],
        "additionalProperties": false,
        "properties": {
          "id": {
            "type": "string",
            "format": "uuid"
          },
          "name": {
            "type": "string",
            "minLength": 1,
            "maxLength": 50
          },
          "is_default": {
            "type": "boolean"
          },
          "sort_order": {
            "type": "integer",
            "minimum": 0,
            "maximum": 100000
          },
          "created_at": {
            "type": "string",
            "format": "date-time"
          },
          "updated_at": {
            "type": "string",
            "format": "date-time"
          }
        }
      },
      "CategoryTombstone": {
        "type": "object",
        "required": [
          "id",
          "deleted",
          "deleted_at",
          "updated_at"
        ],
        "additionalProperties": false,
        "properties": {
          "id": {
            "type": "string",
            "format": "uuid"
          },
          "deleted": {
            "const": true
          },
          "deleted_at": {
            "type": "string",
            "format": "date-time"
          },
          "updated_at": {
            "type": "string",
            "format": "date-time"
          }
        }
      },
      "CategoryItem": {
        "oneOf": [
          {
            "$ref": "#/components/schemas/Category"
          },
          {
            "$ref": "#/components/schemas/CategoryTombstone"
          }
        ]
      },
      "CategoryCreate": {
        "type": "object",
        "required": [
          "name"
        ],
        "additionalProperties": false,
        "properties": {
          "name": {
            "type": "string",
            "minLength": 1,
            "maxLength": 50,
            "description": "Trimmed/NFC; unique per user ignoring case; Default is reserved."
          }
        }
      },
      "CategoryUpdate": {
        "type": "object",
        "minProperties": 1,
        "additionalProperties": false,
        "properties": {
          "name": {
            "type": "string",
            "minLength": 1,
            "maxLength": 50
          },
          "sort_order": {
            "type": "integer",
            "minimum": 0,
            "maximum": 100000
          }
        }
      },
      "CategoryPage": {
        "type": "object",
        "required": [
          "items",
          "next_cursor",
          "has_more"
        ],
        "additionalProperties": false,
        "properties": {
          "items": {
            "type": "array",
            "items": {
              "$ref": "#/components/schemas/CategoryItem"
            }
          },
          "next_cursor": {
            "type": [
              "string",
              "null"
            ]
          },
          "has_more": {
            "type": "boolean"
          }
        }
      },
      "Progress": {
        "type": "object",
        "required": [
          "id",
          "title_ref",
          "type",
          "ids",
          "season",
          "episode",
          "position_seconds",
          "duration_seconds",
          "watched",
          "client_updated_at",
          "created_at",
          "updated_at"
        ],
        "additionalProperties": false,
        "properties": {
          "id": {
            "type": "string",
            "format": "uuid"
          },
          "title_ref": {
            "$ref": "#/components/schemas/TitleRef"
          },
          "type": {
            "$ref": "#/components/schemas/MediaType"
          },
          "ids": {
            "$ref": "#/components/schemas/Ids"
          },
          "season": {
            "type": [
              "integer",
              "null"
            ],
            "minimum": 0,
            "maximum": 9999
          },
          "episode": {
            "type": [
              "integer",
              "null"
            ],
            "minimum": 1,
            "maximum": 99999
          },
          "position_seconds": {
            "type": "number",
            "minimum": 0
          },
          "duration_seconds": {
            "type": [
              "number",
              "null"
            ],
            "exclusiveMinimum": 0
          },
          "watched": {
            "type": "boolean"
          },
          "client_updated_at": {
            "type": "string",
            "format": "date-time"
          },
          "created_at": {
            "type": "string",
            "format": "date-time"
          },
          "updated_at": {
            "type": "string",
            "format": "date-time"
          }
        }
      },
      "ProgressTombstone": {
        "type": "object",
        "required": [
          "id",
          "title_ref",
          "type",
          "ids",
          "season",
          "episode",
          "deleted",
          "deleted_at",
          "updated_at"
        ],
        "additionalProperties": false,
        "properties": {
          "id": {
            "type": "string",
            "format": "uuid"
          },
          "title_ref": {
            "$ref": "#/components/schemas/TitleRef"
          },
          "type": {
            "$ref": "#/components/schemas/MediaType"
          },
          "ids": {
            "$ref": "#/components/schemas/Ids"
          },
          "season": {
            "type": [
              "integer",
              "null"
            ]
          },
          "episode": {
            "type": [
              "integer",
              "null"
            ]
          },
          "deleted": {
            "const": true
          },
          "deleted_at": {
            "type": "string",
            "format": "date-time"
          },
          "updated_at": {
            "type": "string",
            "format": "date-time"
          }
        }
      },
      "ProgressItem": {
        "oneOf": [
          {
            "$ref": "#/components/schemas/Progress"
          },
          {
            "$ref": "#/components/schemas/ProgressTombstone"
          }
        ]
      },
      "ProgressInput": {
        "type": "object",
        "required": [
          "title_ref",
          "type",
          "position_seconds",
          "client_updated_at"
        ],
        "additionalProperties": false,
        "properties": {
          "title_ref": {
            "$ref": "#/components/schemas/TitleRef"
          },
          "type": {
            "$ref": "#/components/schemas/MediaType"
          },
          "season": {
            "type": [
              "integer",
              "null"
            ],
            "minimum": 0,
            "maximum": 9999,
            "description": "Required for tv/anime (0 means specials); must be null/omitted for movie."
          },
          "episode": {
            "type": [
              "integer",
              "null"
            ],
            "minimum": 1,
            "maximum": 99999,
            "description": "Required for tv/anime; must be null/omitted for movie."
          },
          "position_seconds": {
            "type": "number",
            "minimum": 0
          },
          "duration_seconds": {
            "type": [
              "number",
              "null"
            ],
            "exclusiveMinimum": 0
          },
          "watched": {
            "type": "boolean",
            "description": "Explicit true or false sets watched manually; when omitted, 90% of a known duration marks watched."
          },
          "client_updated_at": {
            "type": "string",
            "format": "date-time",
            "description": "Reject if more than 5 minutes in the future; older than stored is ignored."
          },
          "base_updated_at": {
            "type": "string",
            "format": "date-time",
            "description": "Last updated_at the client observed for this title. If any episode has newer server progress, the write is skipped and applied=false returns that newer record."
          }
        }
      },
      "ProgressUpdateResponse": {
        "type": "object",
        "required": [
          "applied",
          "progress"
        ],
        "additionalProperties": false,
        "properties": {
          "applied": {
            "type": "boolean"
          },
          "progress": {
            "$ref": "#/components/schemas/Progress"
          }
        }
      },
      "ProgressPage": {
        "type": "object",
        "required": [
          "items",
          "next_cursor",
          "has_more"
        ],
        "additionalProperties": false,
        "properties": {
          "items": {
            "type": "array",
            "items": {
              "$ref": "#/components/schemas/ProgressItem"
            }
          },
          "next_cursor": {
            "type": [
              "string",
              "null"
            ]
          },
          "has_more": {
            "type": "boolean"
          }
        }
      },
      "ProgressBatchInput": {
        "type": "object",
        "required": [
          "items"
        ],
        "additionalProperties": false,
        "properties": {
          "items": {
            "type": "array",
            "minItems": 1,
            "maxItems": 100,
            "items": {
              "$ref": "#/components/schemas/ProgressInput"
            }
          }
        }
      },
      "BatchResultItem": {
        "type": "object",
        "required": [
          "index",
          "outcome"
        ],
        "additionalProperties": false,
        "properties": {
          "index": {
            "type": "integer",
            "minimum": 0
          },
          "outcome": {
            "type": "string",
            "enum": [
              "applied",
              "ignored_stale",
              "invalid"
            ]
          },
          "progress": {
            "$ref": "#/components/schemas/Progress"
          },
          "error": {
            "$ref": "#/components/schemas/Error"
          }
        }
      },
      "BatchSummary": {
        "type": "object",
        "required": [
          "total",
          "applied",
          "ignored",
          "invalid"
        ],
        "additionalProperties": false,
        "properties": {
          "total": {
            "type": "integer",
            "minimum": 0
          },
          "applied": {
            "type": "integer",
            "minimum": 0
          },
          "ignored": {
            "type": "integer",
            "minimum": 0
          },
          "invalid": {
            "type": "integer",
            "minimum": 0
          }
        }
      },
      "ProgressBatchResponse": {
        "type": "object",
        "required": [
          "results",
          "summary"
        ],
        "additionalProperties": false,
        "properties": {
          "results": {
            "type": "array",
            "items": {
              "$ref": "#/components/schemas/BatchResultItem"
            }
          },
          "summary": {
            "$ref": "#/components/schemas/BatchSummary"
          }
        }
      }
    }
  }
}
"#####;

/// Complete OpenAPI 3.1 JSON document (pretty-printed).
pub fn spec_json() -> String {
    SPEC_JSON.to_string()
}

/// Parsed OpenAPI document for in-process docs routes and tests.
pub fn spec_value() -> Value {
    serde_json::from_str(SPEC_JSON).expect("embedded OpenAPI document must be valid JSON")
}
