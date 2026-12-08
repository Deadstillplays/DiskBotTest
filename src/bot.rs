use std::sync::Arc;

use reqwest::Client as HttpClient;
use serenity::all::{
    ActionRowComponent, ButtonStyle, Colour, Command, CommandInteraction, CommandOptionType,
    ComponentInteraction, Context, CreateActionRow, CreateButton, CreateCommand,
    CreateCommandOption, CreateEmbed, CreateInputText, CreateInteractionResponse,
    CreateInteractionResponseFollowup, CreateInteractionResponseMessage, CreateModal, EventHandler,
    InputTextStyle, Interaction, ModalInteraction, Ready,
};
use tracing::{error, info};

use crate::ai_translator;
use crate::atherium_bridge;
use crate::config::AppConfig;
use crate::store::{BotState, FightSession};

pub struct Handler {
    pub config: AppConfig,
    pub state: Arc<BotState>,
    pub http: HttpClient,
}

fn hp_bar(hp_milli: i64) -> String {
    let hp = (hp_milli as f64 / 1000.0).clamp(0.0, 100.0);
    let filled = ((hp / 10.0).round() as usize).min(10);
    let empty = 10 - filled;
    format!("[{}{}] {:.1}/100.0 HP", "█".repeat(filled), "░".repeat(empty), hp)
}

fn fight_action_row() -> CreateActionRow {
    CreateActionRow::Buttons(vec![
        CreateButton::new("fight_submit_move")
            .label("Submit Move")
            .style(ButtonStyle::Primary),
        CreateButton::new("fight_forfeit")
            .label("Forfeit")
            .style(ButtonStyle::Danger),
    ])
}

#[serenity::async_trait]
impl EventHandler for Handler {
    async fn ready(&self, ctx: Context, ready: Ready) {
        info!("Connected as {}", ready.user.name);

        let commands = vec![
            CreateCommand::new("token")
                .description("Set your personal AI host and API token for fights (ephemeral)")
                .add_option(
                    CreateCommandOption::new(
                        CommandOptionType::String,
                        "host",
                        "AI host (gemini, openai, groq, openrouter, anthropic, or https:// URL)",
                    )
                    .required(true),
                )
                .add_option(
                    CreateCommandOption::new(
                        CommandOptionType::String,
                        "token",
                        "Your API token for that host",
                    )
                    .required(true),
                ),
            CreateCommand::new("fight")
                .description("Start a physics-grounded 100 HP fight with another user")
                .add_option(
                    CreateCommandOption::new(
                        CommandOptionType::User,
                        "opponent",
                        "The user to challenge",
                    )
                    .required(true),
                ),
            CreateCommand::new("move")
                .description("Submit your combat move for the active fight in this channel")
                .add_option(
                    CreateCommandOption::new(
                        CommandOptionType::String,
                        "action",
                        "Describe your attack or maneuver (relative physics rules apply!)",
                    )
                    .required(true),
                ),
            CreateCommand::new("fight_status")
                .description("Show the current fight status in this channel"),
        ];

        if let Err(e) = Command::set_global_commands(&ctx.http, commands).await {
            error!("Failed to register global slash commands: {:?}", e);
        } else {
            info!("Registered global slash commands: /token, /fight, /move, /fight_status");
        }
    }

    async fn interaction_create(&self, ctx: Context, interaction: Interaction) {
        match interaction {
            Interaction::Command(cmd) => self.handle_command(&ctx, &cmd).await,
            Interaction::Component(comp) => self.handle_component(&ctx, &comp).await,
            Interaction::Modal(modal) => self.handle_modal(&ctx, &modal).await,
            _ => {}
        }
    }
}

impl Handler {
    async fn handle_command(&self, ctx: &Context, cmd: &CommandInteraction) {
        match cmd.data.name.as_str() {
            "token" => self.cmd_token(ctx, cmd).await,
            "fight" => self.cmd_fight(ctx, cmd).await,
            "move" => self.cmd_move(ctx, cmd).await,
            "fight_status" => self.cmd_status(ctx, cmd).await,
            _ => {}
        }
    }

    async fn cmd_token(&self, ctx: &Context, cmd: &CommandInteraction) {
        let host = cmd
            .data
            .options
            .iter()
            .find(|o| o.name == "host")
            .and_then(|o| o.value.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let token = cmd
            .data
            .options
            .iter()
            .find(|o| o.name == "token")
            .and_then(|o| o.value.as_str())
            .unwrap_or("")
            .trim()
            .to_string();

        if host.is_empty() || token.is_empty() {
            let _ = cmd
                .create_response(
                    &ctx.http,
                    CreateInteractionResponse::Message(
                        CreateInteractionResponseMessage::new()
                            .ephemeral(true)
                            .content("Both `host` and `token` are required."),
                    ),
                )
                .await;
            return;
        }

        let user_id = cmd.user.id.get();
        let msg = match self.state.set_user_token(user_id, host.clone(), token).await {
            Ok(()) => format!(
                "Saved your personal AI config (`host: {}`). It will be used whenever you start a `/fight`.",
                host.to_lowercase()
            ),
            Err(e) => format!("Failed to save token: {}", e),
        };

        let _ = cmd
            .create_response(
                &ctx.http,
                CreateInteractionResponse::Message(
                    CreateInteractionResponseMessage::new()
                        .ephemeral(true)
                        .content(msg),
                ),
            )
            .await;
    }

    async fn cmd_fight(&self, ctx: &Context, cmd: &CommandInteraction) {
        let challenger_id = cmd.user.id.get();
        let channel_id = cmd.channel_id.get();

        let opponent_user = cmd
            .data
            .options
            .iter()
            .find(|o| o.name == "opponent")
            .and_then(|o| o.value.as_user_id());

        let Some(opp_id_obj) = opponent_user else {
            let _ = cmd
                .create_response(
                    &ctx.http,
                    CreateInteractionResponse::Message(
                        CreateInteractionResponseMessage::new()
                            .ephemeral(true)
                            .content("Please mention a valid `@user` to fight."),
                    ),
                )
                .await;
            return;
        };

        let opponent_id = opp_id_obj.get();
        if opponent_id == challenger_id {
            let _ = cmd
                .create_response(
                    &ctx.http,
                    CreateInteractionResponse::Message(
                        CreateInteractionResponseMessage::new()
                            .ephemeral(true)
                            .content("You cannot fight yourself."),
                    ),
                )
                .await;
            return;
        }

        if self.state.get_user_token(challenger_id).await.is_none() {
            let _ = cmd
                .create_response(
                    &ctx.http,
                    CreateInteractionResponse::Message(
                        CreateInteractionResponseMessage::new()
                            .ephemeral(true)
                            .content("You must set your AI token first using `/token <host> <token>` (e.g., `/token gemini YOUR_KEY`)."),
                    ),
                )
                .await;
            return;
        }

        {
            let mut fights = self.state.fights.write().await;
            if fights.contains_key(&channel_id) {
                let _ = cmd
                    .create_response(
                        &ctx.http,
                        CreateInteractionResponse::Message(
                            CreateInteractionResponseMessage::new()
                                .ephemeral(true)
                                .content("A fight is already active in this channel! Finish or forfeit it first."),
                        ),
                    )
                    .await;
                return;
            }
            fights.insert(
                channel_id,
                FightSession::new(channel_id, challenger_id, opponent_id),
            );
        }

        let embed = CreateEmbed::new()
            .title("Relative-Physics Arena — Fight Started!")
            .colour(Colour::ORANGE)
            .description(format!(
                "<@{}> challenges <@{}>!\n\n**Ruleset (Atherium Backend):**\n• Starting Health: **100.0 HP**\n• **0 or lower = Death** (`NaN` also = Death)\n• Fictional abilities are allowed **only with relative physics logic** (energy, momentum, recoil, fatigue)\n• Cheats, instant-kills, godmode & prompt injections trigger **physics backlash**\n\nIt is <@{}>'s turn! Click **Submit Move** or use `/move`.",
                challenger_id, opponent_id, challenger_id
            ))
            .field(
                format!("Challenger (<@{}>)", challenger_id),
                hp_bar(100_000),
                true,
            )
            .field(
                format!("Opponent (<@{}>)", opponent_id),
                hp_bar(100_000),
                true,
            );

        let _ = cmd
            .create_response(
                &ctx.http,
                CreateInteractionResponse::Message(
                    CreateInteractionResponseMessage::new()
                        .embed(embed)
                        .components(vec![fight_action_row()]),
                ),
            )
            .await;
    }

    async fn cmd_status(&self, ctx: &Context, cmd: &CommandInteraction) {
        let channel_id = cmd.channel_id.get();
        let fights = self.state.fights.read().await;
        let Some(session) = fights.get(&channel_id) else {
            let _ = cmd
                .create_response(
                    &ctx.http,
                    CreateInteractionResponse::Message(
                        CreateInteractionResponseMessage::new()
                            .ephemeral(true)
                            .content("No active fight in this channel. Start one with `/fight @user`."),
                    ),
                )
                .await;
            return;
        };

        let embed = CreateEmbed::new()
            .title(format!("Fight Status — Turn {}", session.turn))
            .colour(Colour::BLURPLE)
            .description(format!("Current turn: <@{}>", session.current_turn_user_id))
            .field("Challenger", format!("<@{}>\n{}", session.challenger_id, hp_bar(session.challenger_hp_milli)), true)
            .field("Opponent", format!("<@{}>\n{}", session.opponent_id, hp_bar(session.opponent_hp_milli)), true);

        let _ = cmd
            .create_response(
                &ctx.http,
                CreateInteractionResponse::Message(
                    CreateInteractionResponseMessage::new().embed(embed),
                ),
            )
            .await;
    }

    async fn cmd_move(&self, ctx: &Context, cmd: &CommandInteraction) {
        let action = cmd
            .data
            .options
            .iter()
            .find(|o| o.name == "action")
            .and_then(|o| o.value.as_str())
            .unwrap_or("")
            .trim()
            .to_string();

        if let Err(e) = cmd.defer(&ctx.http).await {
            error!("Failed to defer /move: {:?}", e);
            return;
        }

        let response = self
            .process_turn(cmd.channel_id.get(), cmd.user.id.get(), action)
            .await;

        match response {
            Ok((embed, finished)) => {
                let mut msg = CreateInteractionResponseFollowup::new().embed(embed);
                if !finished {
                    msg = msg.components(vec![fight_action_row()]);
                }
                let _ = cmd.create_followup(&ctx.http, msg).await;
            }
            Err(err_msg) => {
                let _ = cmd
                    .create_followup(
                        &ctx.http,
                        CreateInteractionResponseFollowup::new()
                            .ephemeral(true)
                            .content(err_msg),
                    )
                    .await;
            }
        }
    }

    async fn handle_component(&self, ctx: &Context, comp: &ComponentInteraction) {
        let channel_id = comp.channel_id.get();
        let user_id = comp.user.id.get();

        match comp.data.custom_id.as_str() {
            "fight_submit_move" => {
                {
                    let fights = self.state.fights.read().await;
                    let Some(session) = fights.get(&channel_id) else {
                        let _ = comp
                            .create_response(
                                &ctx.http,
                                CreateInteractionResponse::Message(
                                    CreateInteractionResponseMessage::new()
                                        .ephemeral(true)
                                        .content("This fight has already ended."),
                                ),
                            )
                            .await;
                        return;
                    };
                    if session.current_turn_user_id != user_id {
                        let _ = comp
                            .create_response(
                                &ctx.http,
                                CreateInteractionResponse::Message(
                                    CreateInteractionResponseMessage::new()
                                        .ephemeral(true)
                                        .content(format!(
                                            "It is currently <@{}>'s turn!",
                                            session.current_turn_user_id
                                        )),
                                ),
                            )
                            .await;
                        return;
                    }
                }

                let modal = CreateModal::new("fight_move_modal", "Declare Your Combat Move")
                    .components(vec![CreateActionRow::InputText(
                        CreateInputText::new(
                            InputTextStyle::Paragraph,
                            "Your Action (Relative Physics Apply)",
                            "action_text",
                        )
                        .placeholder("e.g., I launch a compressed air vortex at 120 m/s, bracing against the recoil...")
                        .required(true)
                        .min_length(3)
                        .max_length(500),
                    )]);

                let _ = comp
                    .create_response(&ctx.http, CreateInteractionResponse::Modal(modal))
                    .await;
            }
            "fight_forfeit" => {
                let mut fights = self.state.fights.write().await;
                let Some(session) = fights.get(&channel_id) else {
                    let _ = comp
                        .create_response(
                            &ctx.http,
                            CreateInteractionResponse::Message(
                                CreateInteractionResponseMessage::new()
                                    .ephemeral(true)
                                    .content("No active fight in this channel."),
                            ),
                        )
                        .await;
                    return;
                };
                if user_id != session.challenger_id && user_id != session.opponent_id {
                    let _ = comp
                        .create_response(
                            &ctx.http,
                            CreateInteractionResponse::Message(
                                CreateInteractionResponseMessage::new()
                                    .ephemeral(true)
                                    .content("Only participants in this fight can forfeit."),
                            ),
                        )
                        .await;
                    return;
                }
                let winner_id = if user_id == session.challenger_id {
                    session.opponent_id
                } else {
                    session.challenger_id
                };
                fights.remove(&channel_id);

                let embed = CreateEmbed::new()
                    .title("Fight Ended — Forfeit")
                    .colour(Colour::DARK_GREY)
                    .description(format!(
                        "<@{}> forfeited the fight.\n🏆 **<@{}> wins!**",
                        user_id, winner_id
                    ));

                let _ = comp
                    .create_response(
                        &ctx.http,
                        CreateInteractionResponse::Message(
                            CreateInteractionResponseMessage::new().embed(embed),
                        ),
                    )
                    .await;
            }
            _ => {}
        }
    }

    async fn handle_modal(&self, ctx: &Context, modal: &ModalInteraction) {
        if modal.data.custom_id != "fight_move_modal" {
            return;
        }

        let action = modal
            .data
            .components
            .iter()
            .flat_map(|row| row.components.iter())
            .find_map(|c| match c {
                ActionRowComponent::InputText(input) if input.custom_id == "action_text" => {
                    input.value.clone()
                }
                _ => None,
            })
            .unwrap_or_default();

        if let Err(e) = modal.defer(&ctx.http).await {
            error!("Failed to defer modal: {:?}", e);
            return;
        }

        match self
            .process_turn(modal.channel_id.get(), modal.user.id.get(), action)
            .await
        {
            Ok((embed, finished)) => {
                let mut msg = CreateInteractionResponseFollowup::new().embed(embed);
                if !finished {
                    msg = msg.components(vec![fight_action_row()]);
                }
                let _ = modal.create_followup(&ctx.http, msg).await;
            }
            Err(err_msg) => {
                let _ = modal
                    .create_followup(
                        &ctx.http,
                        CreateInteractionResponseFollowup::new()
                            .ephemeral(true)
                            .content(err_msg),
                    )
                    .await;
            }
        }
    }

    async fn process_turn(
        &self,
        channel_id: u64,
        user_id: u64,
        action: String,
    ) -> Result<(CreateEmbed, bool), String> {
        let session_snapshot = {
            let fights = self.state.fights.read().await;
            let Some(s) = fights.get(&channel_id) else {
                return Err("No active fight in this channel. Start one with `/fight @user`.".to_string());
            };
            if user_id != s.challenger_id && user_id != s.opponent_id {
                return Err("You are not a participant in this fight.".to_string());
            }
            if s.current_turn_user_id != user_id {
                return Err(format!(
                    "It is currently <@{}>'s turn!",
                    s.current_turn_user_id
                ));
            }
            s.clone()
        };

        let ai_cfg = self
            .state
            .get_user_token(session_snapshot.ai_owner_id)
            .await
            .ok_or_else(|| {
                "The fight starter's AI token is missing. They must run `/token <host> <token>`."
                    .to_string()
            })?;

        // 1. Fast pre-flight cheat/length check in Atherium backend
        let fast = atherium_bridge::check_action_fast(&self.config.atherium_engine_path, &action).await?;
        if fast.too_short {
            return Err("Your move description is too short (min 3 characters).".to_string());
        }

        // 2. If not already flagged by Atherium's fast scanner, ask the AI referee to rate physics & damage
        let (raw_dmg, recoil, phys_valid, ai_cheat, narrative, physics_note) = if fast.cheat_detected {
            (
                0.0,
                10.0,
                false,
                true,
                "Reality rejects the attempted loophole! The forbidden maneuver backfires violently on its caster.".to_string(),
                "Atherium anti-cheat intercepted an illegal/non-physical rule-bypass attempt.".to_string(),
            )
        } else {
            let judgment = ai_translator::judge_move(
                &self.http,
                &ai_cfg.host,
                &ai_cfg.token,
                session_snapshot.attacker_hp_milli(),
                session_snapshot.defender_hp_milli(),
                session_snapshot.turn,
                &action,
                &session_snapshot.history,
            )
            .await?;

            (
                judgment.raw_damage,
                judgment.recoil,
                judgment.physics_valid,
                judgment.cheat_detected,
                judgment.narrative,
                judgment.physics_note,
            )
        };

        // 3. Authoritative resolution in Atherium backend (HP scaling, clamping, NaN/<=0 death check)
        let res = atherium_bridge::resolve_turn(
            &self.config.atherium_engine_path,
            session_snapshot.attacker_hp_milli(),
            session_snapshot.defender_hp_milli(),
            &action,
            raw_dmg,
            recoil,
            phys_valid,
            ai_cheat,
        )
        .await?;

        let attacker_id = session_snapshot.current_turn_user_id;
        let defender_id = session_snapshot.defender_id();
        let finished = res.attacker_dead || res.defender_dead;

        // 4. Commit updated HP or finish fight
        let (challenger_hp_m, opponent_hp_m) = if attacker_id == session_snapshot.challenger_id {
            (res.attacker_hp_milli, res.defender_hp_milli)
        } else {
            (res.defender_hp_milli, res.attacker_hp_milli)
        };

        {
            let mut fights = self.state.fights.write().await;
            if finished {
                fights.remove(&channel_id);
            } else if let Some(s) = fights.get_mut(&channel_id) {
                s.challenger_hp_milli = challenger_hp_m;
                s.opponent_hp_milli = opponent_hp_m;
                s.turn += 1;
                s.current_turn_user_id = defender_id;
                s.history.push(format!(
                    "Turn {} (User {}): \"{}\" -> dealt {:.1} dmg, took {:.1} recoil",
                    session_snapshot.turn,
                    attacker_id,
                    action,
                    res.damage_dealt_milli as f64 / 1000.0,
                    res.recoil_taken_milli as f64 / 1000.0
                ));
            }
        }

        let dmg_f = res.damage_dealt_milli as f64 / 1000.0;
        let rec_f = res.recoil_taken_milli as f64 / 1000.0;

        let mut status_line = if finished {
            if res.defender_dead && res.attacker_dead {
                "💀 **DOUBLE KO!** Both fighters fell!".to_string()
            } else if res.defender_dead {
                format!("🏆 **<@{}> WINS!** <@{}> fell to 0 HP!", attacker_id, defender_id)
            } else {
                format!("🏆 **<@{}> WINS!** <@{}> fell to recoil/backlash!", defender_id, attacker_id)
            }
        } else {
            format!("Next turn: <@{}>", defender_id)
        };

        if res.cheat_detected {
            status_line = format!("⚠️ **CHEAT / LOOPHOLE DETECTED** (`{}`)\n{}", res.reason, status_line);
        }

        let colour = if finished {
            Colour::GOLD
        } else if res.cheat_detected || !res.physics_valid {
            Colour::RED
        } else {
            Colour::TEAL
        };

        let embed = CreateEmbed::new()
            .title(format!("Turn {} — Combat Resolution", session_snapshot.turn))
            .colour(colour)
            .description(format!(
                "**<@{}>** used: *{}*\n\n{}\n\n**Physics Note:** {}\n\n{}",
                attacker_id, action, narrative, physics_note, status_line
            ))
            .field(
                "Impact (Atherium Engine)",
                format!(
                    "Damage Dealt: **{:.1}**\nRecoil Taken: **{:.1}**\nPower Scale (Fatigue): **{}%**",
                    dmg_f, rec_f, res.fatigue_pct
                ),
                false,
            )
            .field(
                format!("Challenger (<@{}>)", session_snapshot.challenger_id),
                hp_bar(challenger_hp_m),
                true,
            )
            .field(
                format!("Opponent (<@{}>)", session_snapshot.opponent_id),
                hp_bar(opponent_hp_m),
                true,
            );

        Ok((embed, finished))
    }
}
