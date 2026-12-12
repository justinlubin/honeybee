module View exposing (view)

import Annotations
import Cell
import Compile
import Complete
import Core
import Dict exposing (Dict)
import Html exposing (..)
import Html.Attributes as A
import Html.Events as E
import Html.Keyed
import Incoming
import Json.Decode as D
import Markdown
import Model exposing (Model)
import SyntaxHighlight
import Update exposing (Msg(..))
import Util
import Version


help : Maybe String -> String -> List (Html Msg) -> Html Msg
help activeHelp id body =
    let
        active =
            activeHelp == Just id
    in
    div
        [ A.classList [ ( "help", True ), ( "help-active", active ) ]
        ]
        [ span
            [ A.class "help-button"
            , E.stopPropagationOn "click" (D.succeed ( UserClickedHelp id, True ))
            ]
            [ text "?" ]
        , div
            [ A.class "help-content"

            -- Cancel the global click handler
            , E.stopPropagationOn "click" (D.succeed ( Nop, True ))
            ]
            body
        ]



-- cellTitle : Cell.Cell -> String
-- cellTitle c =
--     Annotations.removeAll <|
--         case c of
--             Cell.Code { title } ->
--                 title
--             Cell.Choice { typeTitle } ->
--                 typeTitle


type SearchEngine
    = Google
    | DuckDuckGo


searchEngineUrl : SearchEngine -> String -> String
searchEngineUrl se query =
    let
        prefix =
            case se of
                Google ->
                    "https://google.com/search?q="

                DuckDuckGo ->
                    "https://duckduckgo.com/?q="

        encodedQuery =
            String.replace " " "+" query
    in
    prefix ++ encodedQuery


markdown : List (Attribute msg) -> String -> Html msg
markdown attrs s =
    Markdown.toHtmlWith
        { githubFlavored = Just { tables = True, breaks = False }
        , defaultHighlighting = Nothing
        , sanitize = False
        , smartypants = True
        }
        (A.class "markdown" :: attrs)
        s


inlineMarkdown : List (Attribute msg) -> String -> Html msg
inlineMarkdown attrs s =
    markdown (A.class "inline" :: attrs) s


pythonCode : String -> Html msg
pythonCode codeString =
    case SyntaxHighlight.python codeString of
        Ok hCode ->
            SyntaxHighlight.toBlockHtml Nothing hCode

        Err _ ->
            code [] [ text codeString ]


factSelect :
    Core.FactLibrary
    -> String
    -> Core.ProgramIndex
    -> Maybe (Core.Fact String)
    -> Bool
    -> Html Msg
factSelect lib blankName pi mfact enabled =
    let
        selectedName =
            case mfact of
                Just fact ->
                    Just fact.name

                Nothing ->
                    Nothing

        wrap sortKey key title =
            ( sortKey
            , option
                [ A.value key
                , A.selected (Just key == selectedName)
                ]
                [ text title
                ]
            )

        wrappedOptions =
            wrap "" blankName blankName
                :: List.filterMap
                    (\( key, sig ) ->
                        case sig.title of
                            Nothing ->
                                Just (wrap key key key)

                            Just title ->
                                if Annotations.contains Annotations.Intermediate title then
                                    Nothing

                                else
                                    Just (wrap title key title)
                    )
                    lib

        options =
            wrappedOptions
                |> List.sortBy (\( title, _ ) -> title)
                |> List.map (\( _, el ) -> el)
    in
    select
        [ A.disabled (not enabled)
        , A.value (selectedName |> Maybe.withDefault blankName)
        , E.onInput <|
            \key ->
                if key == blankName then
                    UserClearedStep pi

                else
                    UserSetStep pi key
        ]
        options


pane : Bool -> List (Html Msg) -> Html Msg
pane active body =
    div
        [ A.classList
            [ ( "pane", True )
            , ( "pane-inactive", not active )
            ]
        ]
        body


type alias Panel =
    { key : String
    , header : List (Html Msg)
    , body : List (Html Msg)
    , footer : Maybe (List (Html Msg))
    }


panel : Float -> List (Html.Attribute Msg) -> Panel -> Html Msg
panel fraction attrs p =
    let
        bgLine =
            span [ A.class "bg-line" ] []
    in
    Html.Keyed.node "div"
        (A.class "panel"
            :: A.style "width" (String.fromFloat (100 * fraction) ++ "%")
            :: attrs
        )
        [ ( p.key ++ "$header", header [] ([ bgLine, bgLine, bgLine ] ++ p.header) )
        , ( p.key ++ "$body", section [] p.body )
        , ( p.key ++ "$footer"
          , case p.footer of
                Just f ->
                    footer [] f

                Nothing ->
                    text ""
          )
        ]


startNavigationButton : Model -> Html Msg
startNavigationButton model =
    let
        attrs =
            case
                model.program
                    |> Complete.complete { allowPropHoles = True, allowGoalHoles = True }
                    |> Maybe.map Compile.compile
            of
                Just programSource ->
                    [ E.onClick (UserStartedNavigation { programSource = programSource }) ]

                Nothing ->
                    [ A.disabled True ]
    in
    button
        (A.class "right" :: attrs)
        [ text "Continue" ]


goalSpecification : Model -> Panel
goalSpecification model =
    let
        workflowComplete =
            case Util.at 0 model.program.props of
                Just (Just _) ->
                    True

                _ ->
                    False

        maybeProp =
            model.program.props |> Util.asSingleton |> Util.joinMaybe

        description mp =
            case mp |> Maybe.andThen (\p -> p.sig.description) of
                Just d ->
                    markdown [ A.class "goal-specification-info" ] d

                Nothing ->
                    text ""
    in
    { key = "__init"
    , header =
        [ h1 [] [ text "Control Panel" ] ]
    , body =
        [ pane True
            [ h2 []
                [ text "Experimental Workflow"
                , help
                    model.activeHelp
                    "experimental-workflow"
                    [ text "This is the assay that you ran for your experiment. It determines what kinds of analyses you can run." ]
                ]
            , factSelect
                model.library.props
                "Choose an assay…"
                (Core.Prop 0)
                maybeProp
                True
            , description maybeProp
            ]
        , pane workflowComplete
            [ h2 []
                [ text "Goal of Experiment"
                , help
                    model.activeHelp
                    "goal"
                    [ text "This is the computational analysis you want to run on your data. It’s the reason for running the experiment." ]
                ]
            , factSelect
                (model.library.types
                    |> List.filter
                        (\( name, _ ) ->
                            not model.sound || List.member name model.goalSuggestions
                        )
                )
                "Choose a goal…"
                Core.Goal
                model.program.goal
                workflowComplete
            , description model.program.goal
            ]
        ]
    , footer =
        Just [ startNavigationButton model ]
    }


codePanel : Model -> Float -> Html Msg
codePanel model fraction =
    panel
        fraction
        [ A.id "code-panel" ]
        { key = "__code"
        , header =
            [ h1 [] [ text "Code Panel" ]
            , case model.pbnStatus of
                Nothing ->
                    text ""

                Just status ->
                    text ""

            -- Outline!
            -- div
            --     [ A.id "outline" ]
            --     [ details []
            --         [ summary [] [ text "Outline" ]
            --         , ul [] <|
            --             List.indexedMap
            --                 (\_ c ->
            --                     li []
            --                         [ a
            --                             [ A.href "#" ]
            --                           <|
            --                             (if Cell.isChoice c then
            --                                 [ span
            --                                     [ A.class "card-reference"
            --                                     , A.class "cell-choice"
            --                                     ]
            --                                     [ text "Choice"
            --                                     ]
            --                                 , text " "
            --                                 ]
            --                              else
            --                                 []
            --                             )
            --                                 ++ [ text (cellTitle c)
            --                                    ]
            --                         ]
            --                 )
            --                 status.cells
            --         ]
            --     ]
            ]
        , body =
            case model.pbnStatus of
                Nothing ->
                    [ pane False
                        [ p
                            [ A.class "waiting" ]
                            [ text "No code yet! Use the control panel on the right." ]
                        ]
                    ]

                Just status ->
                    let
                        lastChoiceIndex =
                            status.cells
                                |> List.indexedMap
                                    (\i c ->
                                        case c of
                                            Cell.Choice _ ->
                                                Just i

                                            Cell.Code _ ->
                                                Nothing
                                    )
                                |> Util.justs
                                |> Util.last
                    in
                    List.indexedMap
                        (\i c ->
                            cell
                                { lastChoiceIndex = lastChoiceIndex
                                , index = i
                                , diff =
                                    case model.speculativePbnStatus of
                                        Just specStatus ->
                                            Util.findFirst2
                                                (\x y ->
                                                    case ( x, y ) of
                                                        ( Cell.Choice _, Cell.Code _ ) ->
                                                            True

                                                        _ ->
                                                            False
                                                )
                                                (List.reverse status.cells)
                                                (List.reverse specStatus.cells)

                                        Nothing ->
                                            Nothing
                                , done =
                                    case status.output of
                                        Just _ ->
                                            True

                                        Nothing ->
                                            False
                                }
                                c
                        )
                        status.cells
        , footer = Nothing
        }


cell :
    { lastChoiceIndex : Maybe Int
    , index : Int
    , diff : Maybe ( Cell.Cell, Cell.Cell )
    , done : Bool
    }
    -> Cell.Cell
    -> Html Msg
cell ctx c =
    case c of
        Cell.Code cc ->
            section
                ((if ctx.index == 0 && ctx.done then
                    [ A.id "active-choice-cell" ]

                  else
                    []
                 )
                    ++ [ A.class "cell"
                       , A.class "code-cell"
                       ]
                )
                [ details
                    (if cc.openWhenEditing then
                        [ A.attribute "open" "" ]

                     else
                        []
                    )
                    [ summary [] [ h2 [] [ text cc.title ] ]
                    , markdown [] cc.description
                    , div
                        [ A.class "code-container" ]
                        [ pythonCode cc.code ]
                    ]
                ]

        Cell.Choice _ ->
            if Just ctx.index == ctx.lastChoiceIndex then
                case ctx.diff of
                    Just ( _, Cell.Code specCode ) ->
                        section
                            [ A.id "active-choice-cell"
                            , A.class "cell"
                            , A.class "speculating"
                            ]
                            [ h2 [] [ text specCode.title ]
                            , markdown [] specCode.description
                            , div
                                [ A.class "code-container" ]
                                [ pythonCode specCode.code ]
                            ]

                    _ ->
                        section
                            [ A.id "active-choice-cell"
                            , A.class "cell"
                            , A.class "waiting-for-speculation"
                            ]
                            [ span [ A.class "choice" ] [ text "Choice" ]
                            , text " Choose code for this slot in the control panel"
                            ]

            else
                section
                    [ A.class "cell", A.class "dormant" ]
                    [ text "The code that goes here will be filled out using the control panel later"
                    ]


progressLabels : List Cell.Cell -> Dict Int String
progressLabels cells =
    cells
        |> List.filterMap
            (\c ->
                case Cell.phase c of
                    Just { value, description } ->
                        Just ( value, description )

                    Nothing ->
                        Nothing
            )
        |> Dict.fromList


doneProgressBar : Dict Int String -> Html Msg
doneProgressBar labels =
    case labels |> Dict.keys |> List.maximum of
        Just high ->
            div [ A.class "progress-bar" ] <|
                List.map
                    (\i ->
                        let
                            label =
                                labels
                                    |> Dict.get i
                                    |> Maybe.withDefault ""
                        in
                        span [ A.class "past" ] [ text label ]
                    )
                    (List.range 0 high)

        Nothing ->
            text ""


progressBar : Dict Int String -> { high : Maybe Int, current : Maybe Core.Phase } -> Html Msg
progressBar labels { high, current } =
    let
        chunk class content =
            span [ A.class class ] content
    in
    case ( high, current ) of
        ( Just h, Just c ) ->
            div [ A.class "progress-bar" ] <|
                List.map
                    (\i ->
                        if i < c.value then
                            chunk "future" []

                        else if i == c.value then
                            chunk "current" [ text c.description ]

                        else
                            let
                                label =
                                    labels
                                        |> Dict.get i
                                        |> Maybe.withDefault ""
                            in
                            chunk "past" [ text label ]
                    )
                    (List.range 0 h)

        _ ->
            text ""


choice : Bool -> Maybe Int -> Maybe String -> Incoming.PbnStatusMessage -> Panel
choice sound highestPhase activeHelp status =
    let
        nextChoice =
            status.cells
                |> List.indexedMap
                    (\i c ->
                        case c of
                            Cell.Code _ ->
                                Nothing

                            Cell.Choice cc ->
                                Just ( i, cc )
                    )
                |> Util.justs
                |> Util.last

        header =
            [ h1 [] [ text "Control Panel" ] ]

        labels =
            progressLabels status.cells
    in
    case status.output of
        Just output ->
            { key = "__done"
            , header = header
            , body =
                [ doneProgressBar labels
                , h2 [] [ text "All done!" ]
                , div [ A.class "markdown" ]
                    [ p [] [ text "You have completed all the choices you need to make." ]

                    -- , p [] [ text "Here’s what to do next:" ]
                    -- , ol []
                    --     [ li [] [ text "Download the notebook using the button below." ]
                    --     , li [] [ text "Open the notebook in Jupyter Lab." ]
                    --     , li [] [ text "Set the parameter variables at the top of the notebook." ]
                    --     , li [] [ text "Fill out any necessary sample sheets in a spreadsheet editor." ]
                    --     , li [] [ text "Run the code on your data!" ]
                    --     ]
                    ]
                ]
            , footer =
                Just
                    [ button
                        [ A.class "left"
                        , E.onClick UserClickedUndo
                        ]
                        [ text "Undo" ]
                    , button
                        [ A.class "big"
                        , E.onClick
                            (UserRequestedDownload
                                { filename = "pipeline.ipynb"
                                , text = output
                                }
                            )
                        ]
                        [ text "Download Notebook" ]
                    ]
            }

        Nothing ->
            case nextChoice of
                Just ( cellIndex, cc ) ->
                    let
                        maybePbnChoiceIndex =
                            cc.selectedFunctionChoice
                                |> Maybe.andThen
                                    (\fci -> Util.at fci cc.functionChoices)
                                |> Maybe.andThen
                                    (\fc -> Util.at fc.selectedMetadataChoice fc.metadataChoices)
                                |> Maybe.map
                                    (\mc -> mc.choiceIndex)

                        selectionMade =
                            case cc.selectedFunctionChoice of
                                Just _ ->
                                    True

                                Nothing ->
                                    False
                    in
                    { key =
                        status.cells
                            |> List.filter (\c -> not (Cell.isChoice c))
                            |> List.length
                            |> String.fromInt
                    , header = header
                    , body =
                        (if sound then
                            [ progressBar labels { high = highestPhase, current = cc.phase }
                            , h2 []
                                [ span [ A.class "choice" ] [ text "Choice" ]
                                , text " "
                                , text (Annotations.removeAll cc.typeTitle)
                                , help
                                    activeHelp
                                    "choice-type-title"
                                    [ text "This is information about the part of the analysis you are currently working on. You’ll need to choose one of the “next steps” below based on your judgment call for what is right for your experiment!" ]
                                ]
                            , case cc.typeDescription of
                                Just desc ->
                                    markdown [] desc

                                Nothing ->
                                    text ""
                            , h3
                                [ A.class "choices-header" ]
                                [ text "Choices for next step"
                                , help
                                    activeHelp
                                    "choice-next-steps"
                                    [ text "These are the “next steps” you can choose between for this part of the analysis." ]
                                ]
                            ]

                         else
                            []
                        )
                            ++ [ Html.Keyed.ul
                                    [ A.class "function-choices" ]
                                    (List.indexedMap
                                        (\functionIndex fc ->
                                            ( fc.functionTitle
                                            , functionChoice
                                                { cellIndex = cellIndex
                                                , functionIndex = functionIndex
                                                , selected =
                                                    Just functionIndex == cc.selectedFunctionChoice
                                                }
                                                fc
                                            )
                                        )
                                        cc.functionChoices
                                    )
                               ]
                    , footer =
                        Just
                            [ button
                                [ A.class "left"
                                , E.onClick UserClickedUndo
                                ]
                                [ text "Undo" ]
                            , button
                                [ A.class "right"
                                , A.disabled (not selectionMade)
                                , E.onClick <|
                                    UserDeselectedFunction
                                        { cellIndex = cellIndex }
                                ]
                                [ text "Clear selection" ]
                            , button
                                ([ A.class "right"
                                 , A.disabled (not selectionMade)
                                 ]
                                    ++ (case maybePbnChoiceIndex of
                                            Just i ->
                                                [ E.onClick (UserMadePbnChoice i) ]

                                            Nothing ->
                                                []
                                       )
                                )
                                [ text "Continue" ]
                            ]
                    }

                Nothing ->
                    { key = "__wrong"
                    , header = header
                    , body = [ p [] [ text "Something has gone wrong… please try refreshing the page!" ] ]
                    , footer = Nothing
                    }


functionChoice :
    { cellIndex : Int, functionIndex : Int, selected : Bool }
    -> Cell.FunctionChoice
    -> Html Msg
functionChoice ctx fc =
    let
        maybePbnChoiceIndex =
            Util.at fc.selectedMetadataChoice fc.metadataChoices
                |> Maybe.map (\mc -> mc.choiceIndex)
    in
    if String.startsWith "F_" fc.functionName then
        text ""

    else
        li [ A.classList [ ( "selected", ctx.selected ) ] ]
            [ label []
                [ input
                    [ A.name "function-choice"
                    , A.type_ "radio"
                    , A.checked ctx.selected
                    , E.onClick <|
                        UserSelectedFunction
                            { cellIndex = ctx.cellIndex }
                            ctx.functionIndex
                            maybePbnChoiceIndex
                    ]
                    []
                , strong [] [ text fc.functionTitle ]
                , case fc.use of
                    Just use ->
                        span
                            [ A.class "use" ]
                            [ text " "
                            , inlineMarkdown [] use
                            ]

                    Nothing ->
                        text ""
                ]
            , ul [ A.class "tool-search-info" ] <|
                List.concat
                    [ if fc.search then
                        let
                            searchEngineQuery =
                                fc.functionTitle ++ " bioinformatics"
                        in
                        [ li []
                            [ img [ A.src "assets/google.webp" ] []
                            , a
                                [ A.href (searchEngineUrl Google searchEngineQuery) ]
                                [ text "Google" ]
                            ]
                        , li []
                            [ img [ A.src "assets/duckduckgo.png" ] []
                            , a
                                [ A.href (searchEngineUrl DuckDuckGo searchEngineQuery) ]
                                [ text "DuckDuckGo" ]
                            ]
                        ]

                      else
                        []
                    , case fc.pmid of
                        Just pmid ->
                            [ li []
                                [ img [ A.src "assets/nih.png" ] []
                                , a
                                    [ A.href <|
                                        "https://pubmed.ncbi.nlm.nih.gov/"
                                            ++ pmid
                                            ++ "/"
                                    ]
                                    [ text "Original Paper" ]
                                ]
                            ]

                        Nothing ->
                            []
                    , case fc.googleScholarId of
                        Just gsid ->
                            [ li []
                                [ img [ A.src "assets/google_scholar.png" ] []
                                , a
                                    [ A.href <| "https://scholar.google.com/scholar?cites=" ++ gsid ]
                                    [ text "Papers Using This Tool" ]
                                ]
                            ]

                        Nothing ->
                            []
                    ]
            , case fc.functionDescription of
                Just desc ->
                    details
                        []
                        [ summary [] [ text "More info…" ]
                        , div []
                            [ markdown [] desc
                            , if List.isEmpty fc.hyperparameters then
                                text ""

                              else
                                details []
                                    [ summary [] [ text "Parameters you’ll need to set…" ]
                                    , div [ A.class "markdown" ]
                                        [ p []
                                            [ text "Once you download your script, you will need to set the following parameters at the top of the file:"
                                            ]
                                        , ul []
                                            (List.map
                                                (\h ->
                                                    li []
                                                        [ code [] [ text h.name ]
                                                        , text <|
                                                            ": "
                                                                ++ h.comment
                                                                ++ " (default: "
                                                                ++ h.default
                                                                ++ ")"
                                                        ]
                                                )
                                                fc.hyperparameters
                                            )
                                        ]
                                    ]
                            , case fc.citation of
                                Just citation ->
                                    details [] <|
                                        [ summary [] [ text "Citation information..." ]
                                        , div [ A.class "markdown" ] <|
                                            [ p [] [ text "If you use this tool, please cite:" ]
                                            , blockquote [] [ text citation ]
                                            ]
                                                ++ (case fc.additionalCitations of
                                                        Just acs ->
                                                            [ p [] [ text "Please also cite:" ]
                                                            ]
                                                                ++ List.map
                                                                    (\c ->
                                                                        blockquote
                                                                            []
                                                                            [ text c ]
                                                                    )
                                                                    acs

                                                        Nothing ->
                                                            []
                                                   )
                                        ]

                                Nothing ->
                                    text ""
                            , if List.length fc.metadataChoices > 1 then
                                text ""
                                -- shown in unrestricted choices

                              else
                                text ""
                            ]
                        ]

                Nothing ->
                    text ""
            ]


controlPanel : Model -> Float -> Html Msg
controlPanel model fraction =
    panel
        fraction
        [ A.id "control-panel" ]
        (case model.pbnStatus of
            Nothing ->
                goalSpecification model

            Just status ->
                choice
                    model.sound
                    (model.program.goal
                        |> Maybe.andThen (\goalFact -> goalFact.sig.phase)
                        |> Maybe.map (\phase -> phase.value)
                    )
                    model.activeHelp
                    status
        )


mainMenuBar : Maybe (Html Msg) -> Html Msg
mainMenuBar overrideTitle =
    div [ A.class "menu-bar" ] <|
        case overrideTitle of
            Just title ->
                [ div [ A.class "menu-bar-center" ] [ title ] ]

            Nothing ->
                [ div [ A.class "menu-bar-left" ]
                    [ span []
                        [ text "🐝 "
                        , b
                            []
                            [ a [ A.href "https://honeybee-lang.org" ] [ text "Honeybee" ]
                            ]
                        , text " (homepage)"
                        ]
                    , span []
                        [ img
                            [ A.src "assets/zulip-icon-circle.svg"
                            , A.width 20
                            , A.height 20
                            ]
                            []
                        , text " "
                        , b []
                            [ a
                                [ A.href "https://chat.honeybee-lang.org" ]
                                [ text "Zulip" ]
                            ]
                        , text " (say hi, ask for help)"
                        ]
                    , span []
                        [ text "📓 "
                        , b []
                            [ a
                                [ A.href "launch-notebook.sh"
                                , A.download "launch-notebook.sh"
                                ]
                                [ text "Download notebook launcher" ]
                            ]
                        ]
                    ]
                , div [ A.class "menu-bar-right" ]
                    [ span
                        [ A.class "version-number" ]
                        [ text <| " build " ++ Version.build
                        , if not Version.stable then
                            span [ A.class "unstable-indicator" ] [ text " UNSTABLE" ]

                          else
                            text ""
                        ]
                    ]
                ]


dragHandle : Html Msg
dragHandle =
    div
        [ A.id "drag-handle"
        , E.onMouseDown UserMouseDownedHandle
        ]
        []


view : Model -> Html Msg
view model =
    div
        [ A.id "root"
        , A.style "user-select" <|
            case model.dragHandleState of
                Model.Static _ ->
                    "auto"

                Model.Moving _ ->
                    "none"
        , A.classList [ ( "sound", model.sound ), ( "in-user-study", Model.inUserStudy model ) ]
        ]
        [ mainMenuBar
            (if Model.inUserStudy model then
                Just <|
                    if model.sound then
                        b [] [ u [] [ text "Safe" ], text " Choices Only" ]

                    else
                        b [] [ u [] [ text "Unrestricted" ], text " Choices" ]

             else
                Nothing
            )
        , main_ []
            [ codePanel
                model
                (Model.toFraction model.dragHandleState)
            , dragHandle
            , controlPanel
                model
                (1 - Model.toFraction model.dragHandleState)
            ]
        ]
